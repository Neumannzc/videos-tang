use crate::{
    common::*,
    process::{capture, pipe},
    task::Lane,
};
use std::process::Command;

// Equal nominal rates and counts can conceal an irregular sequence. Check
// presentation timestamps, tolerating ordinary container rounding and B-frames.
fn on_frame_grid(data: &[u8], fps: f64, count: usize) -> Result<bool> {
    let mut times = Vec::with_capacity(count);
    for line in std::str::from_utf8(data)?.lines().filter(|l| !l.is_empty()) {
        let t = line.split(',').next().unwrap_or("").parse::<f64>()?;
        if !t.is_finite() || times.len() >= count {
            return Ok(false);
        }
        times.push(t);
    }
    if times.len() != count || times.is_empty() {
        return Ok(false);
    }
    times.sort_unstable_by(f64::total_cmp);
    Ok(times
        .iter()
        .enumerate()
        .all(|(n, t)| (t - times[0] - n as f64 / fps).abs() <= 0.0005))
}

pub fn secs(ms: i64) -> String {
    format!("{:.6}", ms as f64 / 1000.)
}
pub fn even(n: i64) -> i64 {
    n + (n & 1)
}
pub fn ratio(s: &str) -> f64 {
    let Some((a, b)) = s.split_once('/') else {
        return 0.0;
    };
    let n = a.parse::<f64>().unwrap_or_default();
    let d = b.parse::<f64>().unwrap_or_default();
    if d > 0.0 && n.is_finite() {
        n / d
    } else {
        0.0
    }
}
pub fn selection(v: &V, duration: i64) -> Result<(i64, i64)> {
    let s = v.range("start", 0, 0, duration - 1)?;
    let e = v.range("end", duration, s + 1, duration)?;
    Ok((s, e))
}
fn boxes(v: &V, w: i64, h: i64) -> Result<Vec<[i64; 4]>> {
    let mut result: Vec<[i64; 4]> = vec![];
    ensure!(
        (1..=6).contains(&v.arr("boxes").len()),
        "请框选 1 至 6 处区域"
    );
    for item in v.arr("boxes") {
        let b: [i64; 4] = serde_json::from_value(item.clone()).context("选区格式无效")?;
        let [x, y, dx, dy] = b;
        ensure!(
            b.iter().all(|n| *n >= 0 && *n <= 32768 && n % 2 == 0)
                && dx >= 4
                && dy >= 4
                && x + dx <= w
                && y + dy <= h,
            "选区应使用偶数像素，且不能超出画面"
        );
        ensure!(
            !result
                .iter()
                .any(|[a, b, c, d]| x < a + c && *a < x + dx && y < b + d && *b < y + dy),
            "选区不可重叠"
        );
        result.push([x, y, dx, dy]);
    }
    Ok(result)
}
fn repair(i: usize, [x, y, w, h]: [i64; 4], width: i64, height: i64) -> Result<String> {
    if x > 0 && y > 0 && x + w < width && y + h < height {
        return Ok(format!("delogo=x={x}:y={y}:w={w}:h={h}"));
    }
    let mut crops = Vec::new();
    for a in [y - 2, y + h] {
        if (0..=height - 2).contains(&a) {
            crops.push(format!("{w}:2:{x}:{a}"))
        }
    }
    let rows = crops.len();
    for a in [x - 2, x + w] {
        if (0..=width - 2).contains(&a) {
            crops.push(format!("2:{h}:{a}:{y}"))
        }
    }
    let cols = crops.len() - rows;
    ensure!(!crops.is_empty(), "选区过大");
    let dx = if cols == 2 {
        "min(X+1,W-X)"
    } else if x != 0 {
        "X+1"
    } else {
        "W-X"
    };
    let dy = if rows == 2 {
        "min(Y+1,H-Y)"
    } else if y != 0 {
        "Y+1"
    } else {
        "H-Y"
    };
    let labels = (0..crops.len())
        .map(|j| format!("[s{i}_{j}]"))
        .collect::<String>();
    let mut steps = vec![format!("split={}[base{i}]{labels}", 1 + crops.len())];
    for (j, entry) in crops.iter().enumerate() {
        steps.push(format!("[s{i}_{j}]crop={entry}[edge{i}_{j}]"))
    }
    let mut fill = |start: usize, n: usize, dir: &str, axis: &str, d: &str| {
        if n == 0 {
            return String::new();
        }
        let name = format!("{dir}{i}");
        let blur = w.min(h) / 4;
        let mut src = (start..start + n)
            .map(|j| format!("[edge{i}_{j}]"))
            .collect::<String>();
        if n == 2 {
            src += &format!("{dir}stack=2,")
        }
        steps.push(format!(
            "{src}scale={w}:{h}:flags=bilinear,setsar=1,split[a{name}][soft{name}]"
        ));
        steps.push(format!(
            "[soft{name}]boxblur={blur}:2:{}:2[b{name}]",
            (blur / 2).max(1)
        ));
        steps.push(format!(
            "[a{name}][b{name}]blend=all_expr='A+(B-A)*min(1,({d})*2/{axis})'[{name}]"
        ));
        format!("[{name}]")
    };
    let row = fill(0, rows, "v", "H", dy);
    let col = fill(rows, cols, "h", "W", dx);
    let patch = if !row.is_empty() && !col.is_empty() {
        steps.push(format!(
            "{row}{col}blend=all_expr='A+(B-A)*({dy})^2/(({dx})^2+({dy})^2)'[patch{i}]"
        ));
        format!("[patch{i}]")
    } else {
        row + &col
    };
    steps.push(format!("[base{i}]{patch}overlay={x}:{y}"));
    Ok(steps.join(";"))
}
pub fn filter(info: &V, v: &V, mode: &str) -> Result<String> {
    let base = "pad=ceil(iw/2)*2:ceil(ih/2)*2,format=yuv420p";
    if mode == "original" {
        return Ok(base.to_string());
    }
    ensure!(matches!(mode, "repair" | "crop"), "画面处理方式无效");
    let (w, h) = (even(info.n("width", 0)), even(info.n("height", 0)));
    let (mut l, mut r, mut t, mut b) = (0, 0, 0, 0);
    let boxes = boxes(v, w, h)?;
    for &[x, y, dx, dy] in &boxes {
        if dy > h / 2 && dx < w / 2 {
            if 2 * x + dx <= w {
                l = l.max(x + dx)
            } else {
                r = r.max(w - x)
            }
        } else if 2 * y + dy <= h {
            t = t.max(y + dy)
        } else {
            b = b.max(h - y)
        }
    }
    ensure!(w - l - r >= 4 && h - t - b >= 4, "剩余区域过小");
    if mode == "crop" {
        return Ok(format!("{base},crop={}:{}:{l}:{t}", w - l - r, h - t - b));
    }
    let filters = boxes
        .into_iter()
        .enumerate()
        .map(|(i, b)| repair(i, b, w, h))
        .collect::<Result<Vec<_>>>()?;
    Ok(format!("{base},{}", filters.join(",")))
}
impl Engine {
    pub fn ffmpeg(&self, c: &Cancel) -> Result<Command> {
        let mut cmd = self.runtime.ff("ffmpeg", c)?;
        cmd.args([
            "-nostdin",
            "-hide_banner",
            "-v",
            "error",
            "-threads",
            "3",
            "-filter_threads",
            "2",
            "-filter_complex_threads",
            "3",
            "-n",
        ]);
        Ok(cmd)
    }
    pub fn probe_raw(&self, path: &Path, c: &Cancel) -> Result<V> {
        open_regular(path)?;
        let mut cmd = self.runtime.ff("ffprobe", c)?;
        let bytes=capture(cmd.args(["-v","error","-protocol_whitelist","file","-show_entries",
   "stream=codec_type,codec_name,width,height,avg_frame_rate,r_frame_rate,time_base,duration,nb_frames,start_time,sample_rate,channels,pix_fmt:stream_disposition=attached_pic:stream_side_data=rotation:format=duration,start_time,format_name","-of","json"]).arg(path),&[],c,35,2097152)?;
        Ok(serde_json::from_slice(&bytes)?)
    }
    pub fn probe(&self, path: &Path, c: &Cancel) -> Result<V> {
        let data = self.probe_raw(path, c)?;
        let video = data
            .arr("streams")
            .iter()
            .find(|s| s["codec_type"] == "video" && s["disposition"].n("attached_pic", 0) == 0);
        let audio = data
            .arr("streams")
            .iter()
            .find(|s| s["codec_type"] == "audio");
        ensure!(video.is_some() || audio.is_some(), "没有可用的音视频轨道");
        let v = video.unwrap_or(&V::Null);
        let mut w = v.n("width", 0);
        let mut h = v.n("height", 0);
        let rotation = v
            .arr("side_data_list")
            .iter()
            .find_map(|s| s["rotation"].as_i64())
            .unwrap_or_default()
            .rem_euclid(360);
        if rotation % 180 == 90 {
            std::mem::swap(&mut w, &mut h)
        }
        let d = if picture(path) && video.is_some() {
            4000
        } else {
            let seconds = [&data["format"], v, audio.unwrap_or(&V::Null)]
                .iter()
                .find_map(|o| o.s("duration").parse::<f64>().ok())
                .unwrap_or_default();
            (seconds * 1000.).round() as i64
        };
        ensure!(
            (1..=604800000).contains(&d) && w <= 32768 && h <= 32768,
            "时长或画面尺寸无效"
        );
        let avg = ratio(v.s("avg_frame_rate"));
        let base = ratio(v.s("r_frame_rate"));
        let video_start = v.s("start_time").parse::<f64>().unwrap_or(0.);
        let origin = data["format"]
            .s("start_time")
            .parse::<f64>()
            .unwrap_or(video_start);
        let variable = video.is_some()
            && !picture(path)
            && (avg <= 0. || base <= 0. || (avg - base).abs() > 0.0001);
        Ok(
            json!({"width":w,"height":h,"duration":d,"audio":audio.is_some(),"fps":avg,"variable":variable,
     "frameOrigin":(video_start-origin)*1000.,"frameRate":v["avg_frame_rate"],"timeBase":v["time_base"],"rotation":rotation,
     "codec":v.name("codec_name",audio.unwrap_or(&V::Null).s("codec_name")),"frames":v.s("nb_frames").parse::<u64>().ok()}),
        )
    }
    pub fn decode_check(&self, path: &Path, c: &Cancel) -> Result<()> {
        capture(
            self.ffmpeg(c)?
                .args([
                    "-xerror",
                    "-err_detect",
                    "explode",
                    "-protocol_whitelist",
                    "file",
                    "-i",
                ])
                .arg(path)
                .args(["-map", "0:V:0?", "-map", "0:a:0?", "-f", "null", "-"]),
            &[],
            c,
            14400,
            4096,
        )?;
        Ok(())
    }
    pub fn thumbnail(&self, a: &V, ms: Option<i64>, c: &Cancel) -> Result<PathBuf> {
        let src = self.live(a)?;
        ensure!(a.n("width", 0) > 0, "音频没有画面");
        let d = a.n("duration", 0);
        let at = if picture(&src) {
            0
        } else {
            ms.unwrap_or((d * 18 / 100).min(12000)).min(d - 100).max(0)
        };
        let path = inside(&self.cache, format!("thumb/{}-{at}.jpg", a.field("sha")?))?;
        if path.is_file() {
            return Ok(path);
        }
        let _permit = self.jobs.enter(Lane::Thumbnail, c)?;
        if path.is_file() {
            return Ok(path);
        }
        for pos in [at, 0] {
            let mut cmd = self.ffmpeg(c)?;
            if !picture(&src) {
                cmd.args(["-ss", &secs(pos)]);
            }
            let bytes = capture(
                cmd.args(["-protocol_whitelist", "file", "-i"])
                    .arg(&src)
                    .args([
                        "-an",
                        "-frames:v",
                        "1",
                        "-vf",
                        "scale=480:320:force_original_aspect_ratio=decrease",
                        "-q:v",
                        "4",
                        "-threads",
                        "1",
                        "-f",
                        "mjpeg",
                        "pipe:1",
                    ]),
                &[],
                c,
                32,
                4194304,
            )?;
            if bytes.len() > 16 {
                atomic(&path, &bytes)?;
                return Ok(path);
            }
        }
        bail!("无法生成缩略图")
    }
    pub fn waveform(&self, a: &V, start: i64, span: i64, c: &Cancel) -> Result<V> {
        if !a.b("audio") {
            return Ok(json!([]));
        }
        ensure!(
            (1..=180000).contains(&span) && start >= 0 && start <= a.n("duration", 0) - span,
            "波形范围无效"
        );
        let _permit = self.jobs.enter(Lane::Thumbnail, c)?;
        let data = capture(
            self.ffmpeg(c)?
                .args(["-protocol_whitelist", "file", "-ss", &secs(start), "-i"])
                .arg(self.live(a)?)
                .args([
                    "-t",
                    &secs(span),
                    "-map",
                    "0:a:0",
                    "-vn",
                    "-af",
                    "aresample=6000:async=1:first_pts=0",
                    "-ac",
                    "1",
                    "-ar",
                    "6000",
                    "-f",
                    "u8",
                    "pipe:1",
                ]),
            &[],
            c,
            90,
            2097152,
        )?;
        let n = span as usize * 6;
        let count = n.min(1100);
        let peaks = (0..count)
            .map(|i| {
                data.get(i * n / count..data.len().min((i + 1) * n / count))
                    .unwrap_or(&[])
                    .iter()
                    .map(|b| b.abs_diff(128))
                    .max()
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>();
        Ok(json!(peaks))
    }
    pub fn encode_clip(&self, src: &Path, out: &Path, a: &V, v: &V, c: &Cancel) -> Result<V> {
        let (start, end) = selection(v, a.n("duration", 0))?;
        let proxy = v.b("proxy");
        let mut cmd = self.ffmpeg(c)?;
        cmd.args(["-protocol_whitelist", "file", "-ss", &secs(start), "-i"])
            .arg(src)
            .args(["-t", &secs(end - start)]);
        if a.n("width", 0) > 0 {
            let prefix = if proxy {
                "scale='min(960,iw)':'min(960,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2,"
            } else {
                ""
            };
            let vf = format!("{prefix}{}", filter(a, v, v.name("mode", "original"))?);
            cmd.args([
                "-map",
                "0:V:0",
                "-map",
                "0:a:0?",
                "-vf",
                &vf,
                "-c:v",
                "libx264",
                "-preset",
                if proxy { "ultrafast" } else { "veryfast" },
                "-crf",
                if proxy { "24" } else { "17" },
                "-threads",
                "5",
                "-pix_fmt",
                "yuv420p",
            ]);
            if proxy {
                cmd.args(["-g", "24", "-sc_threshold", "0"]);
            }
        } else {
            cmd.args(["-map", "0:a:0", "-vn"]);
        }
        cmd.args([
            "-map_metadata",
            "-1",
            "-map_chapters",
            "-1",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-movflags",
            "+faststart",
            "-progress",
            "pipe:1",
        ])
        .arg(out);
        let mut last = Instant::now();
        pipe(&mut cmd, &[], c, 7200, 0, |chunk| {
            if last.elapsed() > Duration::from_millis(400) && valid_id(v.s("job")) {
                if let Some(t) = String::from_utf8_lossy(chunk)
                    .lines()
                    .find_map(|l| l.strip_prefix("out_time_us=")?.parse::<i64>().ok())
                {
                    self.report(v.s("job"), "视频处理", t / (10 * (end - start)))?;
                    last = Instant::now();
                }
            }
            Ok(())
        })?;
        let info = self.probe(out, c)?;
        ensure!(
            (a.n("width", 0) == 0 || info.n("width", 0) > 0)
                && (!a.b("audio") || info.b("audio"))
                && info.n("duration", 0) >= end - start - 1000,
            "导出结果不完整"
        );
        Ok(info)
    }
    fn proxy_grid(&self, path: &Path, meta: &V, c: &Cancel) -> Result<bool> {
        let count = meta.n("frames", 0);
        if !(1..=1_000_000).contains(&count) {
            return Ok(false);
        }
        let mut cmd = self.runtime.ff("ffprobe", c)?;
        let data = capture(
            cmd.args([
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-select_streams",
                "V:0",
                "-show_entries",
                "packet=pts_time",
                "-of",
                "csv=p=0",
            ])
            .arg(path),
            &[],
            c,
            120,
            20 * 1024 * 1024,
        )?;
        on_frame_grid(&data, meta.f("fps", 0.), count as usize)
    }
    fn proxy_path(&self, a: &V) -> Result<PathBuf> {
        inside(&self.cache, format!("proxy/{}-v1.mp4", a.field("sha")?))
    }
    fn check_proxy(&self, a: &V, c: &Cancel) -> Result<PathBuf> {
        let path = self.proxy_path(a)?;
        let receipt = read_json(&path.with_extension("json")).context("预览未就绪")?;
        ensure!(
            receipt["source"] == a["sha"] && receipt["digest"] == copy_hash(&path, None, c)?,
            "预览已损坏，请重新生成"
        );
        Ok(path)
    }
    pub fn recover_reviews(&self) -> Result<()> {
        let rows=self.list("SELECT data FROM jobs WHERE json_extract(data,'$.kind')='compare' AND json_extract(data,'$.ready')=1",[])?;
        for j in rows {
            let k = id(j.s("id"))?;
            let complete = j["state"] == "done"
                && ["original", "repair", "crop"].iter().all(|mode| {
                    let token = j["variants"].s(mode);
                    valid_id(token)
                        && j["variantHashes"].s(mode).len() == 64
                        && inside(&self.cache, format!("review/{k}/{token}.mp4"))
                            .is_ok_and(|p| p.is_file())
                });
            if !complete {
                self.discard_review(k)?;
            }
        }
        Ok(())
    }
    pub(crate) fn discard_review(&self, k: &str) -> Result<()> {
        let p = inside(&self.cache, format!("review/{}", id(k)?))?;
        let mut db = lock(&self.db);
        let tx = db.transaction()?;
        tx.execute("UPDATE jobs SET data=json_set(json_remove(data,'$.variants','$.variantHashes','$.resume'),'$.ready',json('false')) WHERE id=? AND json_extract(data,'$.kind')='compare'",[k])?;
        if p.is_dir() {
            fs::remove_dir_all(p)?;
        }
        tx.commit()?;
        self.refresh();
        Ok(())
    }
    pub fn media_task(&self, job: &V, r: &V, c: &Cancel) -> Result<V> {
        let a = self.asset(r.s("source"))?;
        let src = self.verified(&a, c)?;
        ensure!(r["sha"].is_null() || a["sha"] == r["sha"], "原片版本已变化");
        let key = id(job.s("id"))?;
        match job.s("kind") {
            "proxy" => {
                let out = self.proxy_path(&a)?;
                if self.check_proxy(&a, c).is_err() {
                    c.check()?;
                    let tmp = Stage::tracked(&self.cache, &self.key)?;
                    let file = tmp.0.join("proxy.mp4");
                    self.encode_clip(&src, &file, &a, &json!({"proxy":true,"job":key}), c)?;
                    self.decode_check(&file, c)?;
                    let digest = copy_hash(&file, None, c)?;
                    self.verified(&a, c)?;
                    c.check()?;
                    if out.try_exists()? {
                        open_regular(&out)?;
                        fs::remove_file(&out)?;
                    }
                    publish(&file, &out)?;
                    save(
                        &out.with_extension("json"),
                        &json!({"source":a["sha"],"digest":digest}),
                    )?;
                }
                // A playable transcode alone cannot establish the source frame.
                // Probe old proxies too. Unknown clocks and VFR stay on the source.
                let p = self.probe(&out, c)?;
                let aligned = [&a, &p].iter().all(|v| {
                    v["variable"] == false
                        && v.f("frameOrigin", 1.).abs() < 0.0001
                        && v.n("frames", 0) > 0
                        && v.f("fps", 0.) > 0.
                }) && a["frames"] == p["frames"]
                    && a["frameRate"] == p["frameRate"]
                    && self.proxy_grid(&src, &a, c).unwrap_or(false)
                    && self.proxy_grid(&out, &p, c).unwrap_or(false);
                c.check()?;
                Ok(json!({"asset":a["id"],"proxySource":a["sha"],"proxyAligned":aligned}))
            }
            "compare" => {
                let tmp = Stage::tracked(&self.cache, &self.key)?;
                let mut ids = json!({});
                let mut hashes = json!({});
                for (pos, mode) in ["original", "repair", "crop"].iter().enumerate() {
                    self.report(
                        key,
                        ["处理原片", "局部修复", "裁剪画面"][pos],
                        pos as i64 * 33,
                    )?;
                    let mut edit = r.clone();
                    edit["mode"] = json!(mode);
                    let file = uid();
                    self.encode_clip(&src, &tmp.0.join(format!("{file}.mp4")), &a, &edit, c)?;
                    hashes[*mode] = json!(copy_hash(&tmp.0.join(format!("{file}.mp4")), None, c)?);
                    ids[*mode] = json!(file);
                }
                self.verified(&a, c)?;
                let dest = inside(&self.cache, format!("review/{key}"))?;
                mkdir(dest.parent().unwrap())?;
                c.check()?;
                fs::rename(&tmp.0, &dest)?;
                Ok(json!({"variants":ids,"variantHashes":hashes,"ready":true,"resume":r}))
            }
            "export" => {
                let mut item = fields(&a, &["site", "author", "url", "bvid", "page"]);
                let mut clip = fields(r, &["source", "start", "end", "mode", "boxes"]);
                clip["sourceHash"] = a["sha"].clone();
                merge(
                    &mut item,
                    json!({"kind":"clip","title":r["title"],"topic":r["category"],"sub":r.s("sub"),"clip":clip}),
                );
                let stage = Stage::tracked(&self.path(CLIP)?, &self.key)?;
                let mut file = stage.0.join("cut.mp4");
                let mut copy = V::Null;
                if let Some(review) = r["review"].as_str().filter(|s| !s.is_empty()) {
                    let j = self.job(review)?;
                    let keys = ["source", "sha", "start", "end", "boxes"];
                    ensure!(
                        j["kind"] == "compare"
                            && j.b("ready")
                            && fields(&j["resume"], &keys) == fields(r, &keys),
                        "预览或选段已变化"
                    );
                    let token = id(j["variants"].field(r.s("mode"))?)?;
                    let copied = copy_hash(
                        &inside(&self.cache, format!("review/{review}/{token}.mp4"))?,
                        Some(&file),
                        c,
                    )?;
                    ensure!(
                        copied == j["variantHashes"].s(r.s("mode")),
                        "预览内容已变化，请重新对比"
                    );
                } else {
                    let candidate = stage.0.join("packets.mp4");
                    copy = self.try_copy(&a, r, &candidate, c)?;
                    if copy.b("copied") {
                        file = candidate;
                    } else {
                        let mut edit = r.clone();
                        edit["job"] = json!(key);
                        self.encode_clip(&src, &file, &a, &edit, c)?;
                    }
                }
                self.verified(&a, c)?;
                if !copy.b("copied") {
                    self.decode_check(&file, c)?;
                }
                if copy.is_object() {
                    item["clip"]["quickCut"] = copy.clone();
                }
                let mut result = self.publish_media(&file, &item, job.s("project"), false, c)?;
                crate::quickcut::attach(&mut result, copy);
                if valid_id(r.s("review")) {
                    let _ = self.discard_review(r.s("review"));
                }
                Ok(result)
            }
            _ => bail!("不支持的媒体任务"),
        }
    }
    pub fn file(&self, k: &str, kind: &str, ms: Option<i64>) -> Result<PathBuf> {
        id(k)?;
        if matches!(kind, "scrub" | "file") {
            let extension = if kind == "scrub" { "jpg" } else { "mp4" };
            let path = inside(&self.cache, format!("scrub/{k}.{extension}"))?;
            if kind == "scrub" || path.is_file() {
                open_regular(&path)?;
                return Ok(path);
            }
        }
        if kind == "file" {
            let tile = inside(&self.cache, format!("segments/{k}.preview.mp4"))?;
            if tile.is_file() {
                self.verify_preview(k)?;
                return Ok(tile);
            }
        }
        if kind == "file" {
            if let Ok(row) = self.one(
                "SELECT data FROM production_artifacts WHERE id=? AND ready=1",
                [k],
            ) {
                let a = &row["artifact"];
                ensure!(
                    a["id"] == k
                        && a.s("relative").starts_with("exports/")
                        && a.s("relative").ends_with(&format!("{k}.mp4")),
                    "交付记录错误"
                );
                let f = self.path(a.s("relative"))?;
                ensure!(
                    open_regular(&f)?.metadata()?.len() == a.n("bytes", 0) as u64,
                    "交付文件已移动或修改"
                );
                return Ok(f);
            }
            let possible=lock(&self.db).query_row("SELECT id FROM jobs WHERE json_extract(data,'$.kind')='compare' AND EXISTS (SELECT 1 FROM json_each(jobs.data,'$.variants') WHERE value=?) LIMIT 1",[k],|r|r.get::<_,String>(0)).optional()?;
            if let Some(review) = possible {
                let path = inside(&self.cache, format!("review/{}/{k}.mp4", id(&review)?))?;
                let j = self.job(&review)?;
                ensure!(
                    j.b("ready")
                        && ["original", "repair", "crop"]
                            .iter()
                            .any(|mode| j["variants"][*mode] == k
                                && hash_file(&path).is_ok_and(|h| j["variantHashes"][*mode] == h)),
                    "对比预览已失效"
                );
                return Ok(path);
            }
        }
        let a = self.asset(k)?;
        if kind == "poster" {
            // The project grid may only read existing covers. Cold thumbnails
            // are requested explicitly when the user expands a single project.
            let d = a.n("duration", 0);
            let at = if picture(Path::new(a.s("file"))) {
                0
            } else {
                (d * 18 / 100).min(12000).min(d - 100).max(0)
            };
            let path = inside(&self.cache, format!("thumb/{}-{at}.jpg", a.field("sha")?))?;
            open_regular(&path)?;
            return Ok(path);
        }
        let src = self.live(&a)?;
        match kind {
            "frame" => self.view_frame(&a, &src, ms.unwrap_or_default()),
            "thumb" => self.thumbnail(&a, ms, &Cancel::new()),
            "proxy" => self.check_proxy(&a, &Cancel::new()),
            "file" => Ok(src),
            _ => bail!("不支持的媒体请求"),
        }
    }
    pub fn media_action(self: &Arc<Self>, method: &str, a: &V) -> Result<V> {
        match method {
            "file" if a["kind"] == "motion" => self.motion_frame(a),
            "file" => Ok(json!(self.file(
                a.s("id"),
                a.name("kind", "file"),
                a["at"].as_i64()
            )?)),
            "location" => {
                let f = if let Some(p) = a["production"].as_str() {
                    let d = self.detail(p)?;
                    PathBuf::from(d.field(match a.s("kind") {
                        "manifest" => "manifestPath",
                        "preview" => "previewPath",
                        _ => "outputPath",
                    })?)
                } else if let Some(k) = a["job"].as_str() {
                    let j = self.job(k)?;
                    ensure!(matches!(j.s("state"), "done" | "existing"), "任务尚未完成");
                    if let Some(key) = j["asset"].as_str() {
                        self.live(&self.asset(key)?)?
                    } else {
                        PathBuf::from(j.field("path")?)
                    }
                } else if let Some(k) = a["id"].as_str() {
                    self.live(&self.asset(k)?)?
                } else {
                    return Ok(
                        json!({"dir":match a.s("kind"){"raw"=>self.path(RAW)?,"clip"=>self.path(CLIP)?,"exports"=>self.path("exports")?,_=>self.root.clone()}}),
                    );
                };
                ensure!(f.exists() && f.is_absolute(), "文件已移动");
                Ok(json!({"file":f}))
            }
            "discard" => {
                self.discard_review(a.s("id"))?;
                Ok(json!(true))
            }
            "wave" => self.waveform(
                &self.asset(a.s("id"))?,
                a.n("start", -1),
                a.n("span", 0),
                &Cancel::new(),
            ),
            "proxy" => {
                let item = self.asset(a.s("id"))?;
                self.live(&item)?;
                let name = format!("兼容预览 · {}", item.s("title"));
                Ok(self
                    .enqueue(
                        "proxy",
                        vec![(name, json!({"source":item["id"],"sha":item["sha"]}))],
                        a,
                    )?
                    .remove(0))
            }
            "edit" => {
                let mut r = fields(
                    &a["edit"],
                    &[
                        "source", "start", "end", "mode", "boxes", "title", "category", "sub",
                        "project", "review", "quickCut",
                    ],
                );
                let item = self.asset(r.s("source"))?;
                ensure!(
                    item["kind"] == "raw"
                        && item.n("width", 0) > 0
                        && !picture(Path::new(item.s("file"))),
                    "请选择原始视频"
                );
                selection(&r, item.n("duration", 0))?;
                filter(&item, &r, r.s("mode"))?;
                r["sha"] = item["sha"].clone();
                r["category"] = json!(text(r.name("category", "我的片段"), 48)?);
                if !r.s("sub").is_empty() {
                    text(r.s("sub"), 48)?;
                }
                let (kind, name) = if a.b("compare") {
                    filter(&item, &r, "crop")?;
                    ("compare", "画面清理对比".into())
                } else {
                    r["title"] = json!(text(r.s("title").trim_end_matches(".mp4"), 100)?);
                    ("export", r.s("title").to_string())
                };
                Ok(self.enqueue(kind, vec![(name, r.clone())], &r)?.remove(0))
            }
            _ => bail!("未知媒体命令"),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proxy_presentation_clock() {
        assert!(on_frame_grid(b"0.0\n0.08\n0.04\n0.12\n", 25., 4).unwrap());
        assert!(!on_frame_grid(b"0.0\n0.05\n0.08\n0.12\n", 25., 4).unwrap());
        assert!(!on_frame_grid(b"0.0\n0.04\n0.04\n0.12\n", 25., 4).unwrap());
        assert!(!on_frame_grid(b"0.0\n0.04\n", 25., 3).unwrap());
    }
    #[test]
    fn areas() {
        let i = json!({"width":1279,"height":719});
        let b = json!({"boxes":[[0,0,42,20],[80,536,90,124]]});
        assert!(filter(&i, &b, "crop")
            .unwrap()
            .ends_with("crop=1280:516:0:20"));
        assert!(filter(&i, &b, "repair").unwrap().contains("blend=all_expr"));
        for invalid in [
            json!([[1, 2, 6, 4]]),
            json!([[0, 0, 8, 4], [6, 0, 8, 4]]),
            json!([[0, 0, 1280, 720]]),
        ] {
            assert!(filter(&i, &json!({"boxes":invalid}), "repair").is_err())
        }
    }
}
