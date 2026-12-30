//! Final-quality, silent video only. The worker can read receipts and stage
//! candidates. Only the catalog owner can admit them after a full decode.
use super::*;
use crate::{
    process::capture,
    render::{maps, Output},
};

const MIB: u64 = 1 << 20;
const BUDGET: u64 = 2048 * MIB;
const MAX_SEGMENTS: i64 = 900;

fn capacity(s: &V, output: u64, cache: u64) -> bool {
    let seconds = (s.n("end", 0) - s.n("start", 0)) as f64 / 1000.;
    let rate = if s.f("bitrate", 0.) > 0. {
        s.f("bitrate", 0.) * 1e6
    } else {
        (s.f("width", 0.) * s.f("height", 0.) * s.f("fps", 0.) * 0.15).max(1e6)
    };
    let estimate = (rate * seconds / 8.) as u64 + MIB;
    // Private parts, complete silent stream, muxed output, then cache copies.
    seconds <= (4 * MAX_SEGMENTS) as f64
        && estimate * 2 < BUDGET
        && output > 32 * MIB + estimate * 5
        && cache > 32 * MIB + estimate * 2
}

fn ranges(total: i64, fps: f64, direct: bool) -> Vec<(i64, i64)> {
    if direct {
        return vec![(0, total)];
    }
    let step = (fps * 4.).round().max(1.) as i64;
    let mut first = 0;
    let mut out = vec![];
    while first < total {
        // A very short final GOP can have a different reorder delay.
        let last = if total - first <= step + 4 {
            total
        } else {
            first + step
        };
        out.push((first, last));
        first = last;
    }
    out
}

fn visual(item: &V, r: &Renderer) -> Result<String> {
    let mut v = dependency(item);
    if let Some(keys) = v["keys"].as_array_mut() {
        for k in keys {
            if let Some(o) = k.as_object_mut() {
                o.remove("gain");
            }
        }
    }
    if item["kind"] != "text" {
        let src = &r.sources.get(item.s("asset")).context("缺少原片信息")?.meta;
        v["media"] = fields(
            src,
            &[
                "sha",
                "width",
                "height",
                "duration",
                "rotation",
                "fps",
                "frames",
                "codec",
                "timeBase",
                "frameRate",
                "variable",
            ],
        );
    }
    Ok(sha(serde_json::to_vec(&v)?))
}

fn fingerprint(
    r: &Renderer,
    f: &V,
    s: &V,
    hw: bool,
    direct: bool,
    gpu: Option<&str>,
) -> Result<String> {
    let spec = fields(
        s,
        &[
            "width", "height", "fps", "start", "bitrate", "codec", "device",
        ],
    );
    let binary = copy_hash(&std::env::current_exe()?, None, &r.cancel)?;
    let ffmpeg = copy_hash(&r.ffmpeg, None, &r.cancel)?;
    let decoder = copy_hash(&r.decode, None, &r.cancel)?;
    let driver = (hw || gpu.is_some()).then(|| {
        (
            std::env::var("CUDA_VISIBLE_DEVICES").ok(),
            fs::read_to_string("/proc/driver/nvidia/version").ok(),
        )
    });
    Ok(sha(serde_json::to_vec(&(
        "tang-final/1",
        VERSION,
        binary,
        ffmpeg,
        decoder,
        spec,
        f.s("background"),
        hw,
        direct,
        gpu,
        driver,
    ))?))
}

// Include only layers active on the segment's absolute frame grid. The outgoing
// frame of a transition may come from completely outside this interval.
fn keys(r: &Renderer, f: &V, s: &V, root: &str, spans: &[(i64, i64)]) -> Result<Vec<String>> {
    let rows = tracks(f);
    let ms = |index: i64| s.f("start", 0.) + index as f64 * 1000. / s.f("fps", 30.);
    let mut font = None;
    let mut memo = HashMap::new();
    let mut dependency = |v: &V| -> Result<String> {
        if let Some(key) = memo.get(v.s("id")) {
            return Ok(String::clone(key));
        }
        let key = visual(v, r)?;
        memo.insert(v.s("id").to_owned(), key.clone());
        Ok(key)
    };
    let mut list = Vec::with_capacity(spans.len());
    for &(first, last) in spans {
        r.cancel.check()?;
        let (a, b) = (ms(first), ms(last - 1));
        let mut text = false;
        let mut layers = vec![];
        for row in &rows {
            let start = row.partition_point(|i| studio::at_end(i) as f64 <= a);
            let mut group = vec![];
            for (k, &i) in row.iter().enumerate().skip(start) {
                if i.f("start", 0.) > b {
                    break;
                }
                text |= i["kind"] == "text";
                let back = transition(row, k, a.max(i.f("start", 0.)))
                    .map(&mut dependency)
                    .transpose()?;
                group.push((dependency(i)?, back));
            }
            if !group.is_empty() {
                layers.push(group);
            }
        }
        let fonts = if text {
            font.get_or_insert_with(font_signature).as_str()
        } else {
            ""
        };
        list.push(sha(serde_json::to_vec(&(
            root, first, last, layers, fonts,
        ))?));
    }
    Ok(list)
}

fn file(root: &Path, key: &str) -> Result<PathBuf> {
    ensure!(
        key.len() == 64 && key.bytes().all(|v| v.is_ascii_hexdigit()),
        "视频缓存编号无效"
    );
    inside(root, format!("final-{key}.mp4"))
}
fn cached(r: &Renderer, key: &str, dest: &Path) -> Result<bool> {
    let Some(expected) = r.final_receipts.get(key) else {
        return Ok(false);
    };
    let path = file(&r.cache, key)?;
    if !path.try_exists()? {
        return Ok(false);
    }
    // Copy and check the same bytes. Never expose a hard link to the muxer.
    if copy_hash(&path, Some(dest), &r.cancel)? != *expected {
        save(
            &r.dir.join("invalid.json"),
            &json!({"key":key,"digest":expected}),
        )?;
        bail!("成片缓存校验失败");
    }
    Ok(true)
}
fn part(dir: &Path, n: usize) -> PathBuf {
    dir.join(format!("part_{n:05}.mp4"))
}

pub(crate) fn video(
    r: &Renderer,
    f: &V,
    s: &V,
    plan: Option<&[direct::Part]>,
    sound: Option<&Path>,
    out: &Path,
    hw: bool,
) -> Result<V> {
    ensure!(
        !r.preview && capacity(s, free(&r.dir), free(&r.cache)),
        "缓存空间不足或超出复用范围"
    );
    let total = count(s.n("end", 0) - s.n("start", 0), s.f("fps", 30.));
    let spans = ranges(total, s.f("fps", 30.), plan.is_some());
    let mut state = if plan.is_none() {
        Some(Composition::new(r, f, s)?)
    } else {
        None
    };
    let gpu = state
        .as_ref()
        .and_then(|c| c.painter.gpu.as_ref())
        .map(|d| d.1.as_str());
    let root = fingerprint(r, f, s, hw, plan.is_some(), gpu)?;
    let keys = keys(r, f, s, &root, &spans)?;
    let whole = sha(serde_json::to_vec(&("stream/1", s.n("end", 0), &keys))?);
    let video = r.dir.join("final-video.mp4");
    let hit = cached(r, &whole, &video)?;
    let mut stats =
        json!({"engine":"rust-cairo","segments":spans.len(),"hits":0,"videoHit":hit,"reuse":true});
    let mut pending = vec![];
    if let Some(parts) = plan {
        if hit {
            stats["engine"] = json!(if parts.len() == 1 { "ffmpeg" } else { "yuv" });
            direct::visibility(&mut stats, parts, s);
        } else {
            let meta = direct::export(r, parts, s, None, &video, hw)?;
            merge(&mut stats, meta);
        }
        stats["segments"] = json!(1);
    } else if let Some(mut state) = state.take() {
        if hit {
            state.reobserve(0, total)?;
        } else if spans.len() == 1 {
            state.interval(s, 0, total, None, &video, hw)?;
        } else {
            let mut frames = Vec::with_capacity(spans.len());
            let mut ready = Vec::with_capacity(spans.len());
            for (n, &(first, last)) in spans.iter().enumerate() {
                r.cancel.check()?;
                let available = cached(r, &keys[n], &part(&r.dir, n))?;
                if !available {
                    pending.push(json!({"key":keys[n],"n":n}));
                }
                ready.push(available);
                frames.push(last - first);
            }
            stats["hits"] = json!(ready.iter().filter(|v| **v).count());
            let mut n = 0;
            let mut starts = 0;
            while n < spans.len() {
                let (first, last) = spans[n];
                if ready[n] {
                    state.reobserve(first, last)?;
                    n += 1;
                    continue;
                }
                starts += 1;
                let mut stop = n + 1;
                if hw {
                    while stop < spans.len() && !ready[stop] {
                        stop += 1;
                    }
                }
                if stop > n + 1 {
                    let cuts = spans[n + 1..stop]
                        .iter()
                        .map(|(a, _)| a - first)
                        .collect::<Vec<_>>();
                    let encoder = Encoder::nvenc_segments(r, s, n, &cuts)?;
                    state.write_frames(encoder, first, spans[stop - 1].1)?;
                } else {
                    state.interval(s, first, last, None, &part(&r.dir, n), hw)?;
                }
                n = stop;
            }
            stats["encoderStarts"] = json!(starts);
            direct::join_parts(r, &frames, s, None, &video)?;
        }
        ensure!(!state.painter.fallback, "合成设备发生变化");
        stats["gpuLayers"] = json!(state.painter.accelerated);
        if let Some(v) = state.visibility {
            stats["firstVisibleFrames"] = json!(v.first);
            stats["captionBounds"] = json!(v.captions);
        }
    }
    if hit {
        stats["hits"] = stats["segments"].clone();
    } else {
        pending.push(json!({"key":whole,"n":-1}));
    }
    stats["pendingVideo"] = json!(pending);
    // The original mix has been rebuilt from this revision, including ducking.
    let mut mux = r.ff();
    mux.args(["-protocol_whitelist", "file", "-i"]).arg(&video);
    maps(&mut mux, s, sound);
    mux.args(["-c:v", "copy", "-movflags", "+faststart"]);
    if s["codec"] == "hevc" {
        mux.args(["-tag:v", "hvc1"]);
    }
    capture(mux.arg(out), &[], &r.cancel, 21600, 8192)?;
    Ok(stats)
}

fn packet_clock(bytes: &[u8], fps: f64, frames: i64) -> Result<()> {
    let mut pts = Vec::new();
    let mut last = f64::NEG_INFINITY;
    for line in std::str::from_utf8(bytes)?
        .lines()
        .filter(|l| !l.is_empty())
    {
        let mut pair = line.split(',');
        let p = pair.next().context("没有画面时间")?.parse::<f64>()?;
        let d = pair.next().context("没有解码时间")?.parse::<f64>()?;
        ensure!(
            d.is_finite() && d > last && p.is_finite(),
            "成片解码顺序异常"
        );
        last = d;
        pts.push(p);
    }
    ensure!(pts.len() as i64 == frames, "成片视频包数不符");
    pts.sort_unstable_by(f64::total_cmp);
    for (n, t) in pts.iter().enumerate() {
        ensure!(
            (t - n as f64 / fps).abs() <= 0.0005,
            "成片第 {n} 帧有接缝或时间误差"
        );
    }
    Ok(())
}

impl Engine {
    pub(crate) fn final_receipts(&self) -> Result<HashMap<String, String>> {
        let db = lock(&self.db);
        let mut stmt = db.prepare(
            "SELECT fingerprint,digest FROM final_segments ORDER BY touched DESC LIMIT 4096",
        )?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn remember_video(&self, pending: &V, dir: &Path, c: &Cancel) -> Result<u64> {
        let Some(list) = pending.as_array() else {
            bail!("缺少成片记录")
        };
        if list.is_empty() {
            return Ok(0);
        }
        self.verify()?;
        let root = inside(&self.cache, "segments")?;
        let tmp = Stage::tracked(&root, "segments")?;
        let mut bytes = 0;
        let mut receipts = vec![];
        for p in list {
            c.check()?;
            let key = p.field("key")?;
            let path = file(&root, key)?;
            let n = p.range("n", -2, -1, MAX_SEGMENTS)?;
            let source = if n < 0 {
                dir.join("final-video.mp4")
            } else {
                part(dir, n as usize)
            };
            let len = open_regular(&source)?.metadata()?.len();
            ensure!(
                len > 128 && bytes + len < BUDGET && free(&root) > len + 32 * MIB,
                "空间不足，跳过缓存"
            );
            let stage = tmp.0.join(format!("video-{n}.mp4"));
            let digest = copy_hash(&source, Some(&stage), c)?;
            bytes += len;
            receipts.push((key, digest, stage, path));
        }
        self.verify()?;
        let mut db = lock(&self.db);
        let tx = db.transaction()?;
        for (key, digest, stage, path) in receipts {
            c.check()?;
            fs::rename(stage, path)?;
            tx.execute(
                "INSERT OR REPLACE INTO final_segments(fingerprint,digest,touched) VALUES(?,?,?)",
                params![key, digest, now() as i64],
            )?;
        }
        tx.execute("DELETE FROM final_segments WHERE rowid IN (SELECT rowid FROM final_segments ORDER BY touched DESC, rowid DESC LIMIT -1 OFFSET 4096)",[])?;
        tx.commit()?;
        drop(db);
        self.prune_segments(BUDGET)?;
        Ok(bytes)
    }

    fn checked_video(&self, f: &V, s: &V, dir: &Path, c: &Cancel) -> Result<Output> {
        let started = Instant::now();
        let attempt = Stage::new(dir)?;
        let mut out = match self.render_once(f, s, &attempt.0, false, c) {
            Ok(out) => out,
            Err(e) => {
                // Invalidate just the rejected receipt. A later attempt can
                // create a clean entry without deleting an unrelated file.
                if let Ok(bad) = read_json(&attempt.0.join("invalid.json")) {
                    let _ = lock(&self.db).execute(
                        "DELETE FROM final_segments WHERE fingerprint=? AND digest=?",
                        params![bad.s("key"), bad.s("digest")],
                    );
                }
                return Err(e);
            }
        };
        ensure!(out.stats.b("reuse"), "未启用成片复用");
        let mut probe = self.runtime.ff("ffprobe", c)?;
        let times = capture(
            probe
                .args([
                    "-v",
                    "error",
                    "-protocol_whitelist",
                    "file",
                    "-select_streams",
                    "V:0",
                    "-show_entries",
                    "packet=pts_time,dts_time",
                    "-of",
                    "csv=p=0",
                ])
                .arg(&out.file),
            &[],
            c,
            600,
            32 * 1048576,
        )?;
        packet_clock(
            &times,
            s.f("fps", f.f("fps", 30.)),
            out.stats.n("frames", 0),
        )?;
        self.decode_check(&out.file, c)?;
        out.stats["verifiedReuse"] = json!(true);
        let pending = out
            .stats
            .as_object_mut()
            .unwrap()
            .remove("pendingVideo")
            .unwrap_or_default();
        match self.remember_video(&pending, &attempt.0, c) {
            Ok(bytes) => out.stats["cacheWritten"] = json!(bytes),
            Err(_) => {
                c.check()?;
                out.stats["cacheSkipped"] = json!(true);
            }
        }
        self.verify()?;
        c.check()?;
        let dest = dir.join("render.mp4");
        fs::rename(&out.file, &dest)?;
        out.file = dest;
        if out.stats.b("videoHit") {
            out.message += " · 已复用完整视频流";
        } else {
            out.message += &format!(
                " · 复用 {}/{} 段",
                out.stats.n("hits", 0),
                out.stats.n("segments", 0)
            );
        }
        if out.stats.b("cacheSkipped") {
            out.message += " · 缓存未写入";
        }
        out.stats["ms"] = json!(started.elapsed().as_millis() as u64);
        Ok(out)
    }

    pub(crate) fn render_reusable(&self, f: &V, s: &V, dir: &Path, c: &Cancel) -> Result<Output> {
        let started = Instant::now();
        match self.checked_video(f, s, dir, c) {
            Ok(out) => Ok(out),
            Err(error) => {
                c.check()?;
                self.verify()?;
                let mut regular = s.clone();
                regular["reuse"] = json!(false);
                let mut out = self.render_once(f, &regular, dir, false, c)?;
                out.message += " · 复用不可用，已完整导出";
                out.stats["reuseFallback"] =
                    json!(format!("{error:#}").chars().take(240).collect::<String>());
                out.stats["ms"] = json!(started.elapsed().as_millis() as u64);
                Ok(out)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_parts() {
        assert_eq!(
            ranges(300, 25., false),
            vec![(0, 100), (100, 200), (200, 300)]
        );
        assert_eq!(ranges(202, 25., false), vec![(0, 100), (100, 202)]);
        assert_eq!(ranges(302, 25., true), vec![(0, 302)]);
        for fps in [23.976, 25., 29.97, 60.] {
            let spans = ranges(1753, fps, false);
            assert!(spans.windows(2).all(|w| w[0].1 == w[1].0));
            assert_eq!(spans[0].0, 0);
            assert_eq!(spans.last().unwrap().1, 1753);
        }
    }
    #[test]
    fn stale_clocks() {
        assert!(packet_clock(b"0,-0.08\n0.08,-0.04\n0.04,0\n", 25., 3).is_ok());
        assert!(packet_clock(b"0,0\n0,0.04\n", 25., 2).is_err());
        assert!(packet_clock(b"0,0\n0.08,0.04\n", 25., 2).is_err());
        assert!(packet_clock(b"0,0\n0.04,0\n", 25., 2).is_err());
        assert!(packet_clock(b"0,0\n", 25., 2).is_err());
    }
    #[test]
    fn insufficient_space() {
        let s = json!({"width":1920,"height":1080,"fps":25,"end":12000});
        assert!(capacity(&s, BUDGET, BUDGET));
        assert!(!capacity(&s, MIB, BUDGET));
        assert!(!capacity(&s, BUDGET, 12 * MIB));
        assert!(!capacity(
            &json!({"end":7200000,"bitrate":150}),
            u64::MAX,
            u64::MAX
        ));
    }
}
