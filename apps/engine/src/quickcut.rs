//! Conservative opt-in packet copy for unfiltered, closed cuts. Never
//! change a requested boundary to make a stream-copy candidate fit.
use crate::{
    common::*,
    media::{secs, selection},
    process::capture,
    task::Lane,
};

fn ms(s: &V, key: &str) -> Result<f64> {
    let v = s.s(key).parse::<f64>().context("缺少时间戳")? * 1000.;
    ensure!(v.is_finite(), "时间戳无效");
    Ok(v)
}
fn stream<'a>(raw: &'a V, kind: &str) -> Option<&'a V> {
    raw.arr("streams")
        .iter()
        .find(|s| s["codec_type"] == kind && s["disposition"].n("attached_pic", 0) == 0)
}
fn compatible(a: &V, input: &V) -> Result<()> {
    ensure!(
        input.name("mode", "original") == "original"
            && input.arr("boxes").is_empty()
            && input.s("review").is_empty()
            && !input.b("proxy")
            && input.name("fit", "contain") == "contain",
        "画面处理或已生成对比版本"
    );
    ensure!(
        matches!(ext(Path::new(a.s("file"))).as_str(), "mp4" | "mov" | "m4v")
            && matches!(a.s("codec"), "h264" | "hevc")
            && a.n("width", 0) > 0,
        "仅支持 MP4 / MOV 的 H.264 或 H.265 视频"
    );
    ensure!(
        a["variable"] == false && (1.0..=120.).contains(&a.f("fps", 0.)),
        "需要固定帧率"
    );
    ensure!(
        a.n("rotation", 0) == 0 && a.f("frameOrigin", 0.).abs() < 0.51,
        "原片有旋转或非零起始时间"
    );
    ensure!(
        !input.b("mute")
            && input.f("bitrate", 0.) == 0.
            && input.name("device", "auto") == "auto"
            && input.name("codec", a.s("codec")) == a.s("codec"),
        "已指定不同编码、设备、码率或静音"
    );
    ensure!(
        ["width", "height", "fps"]
            .iter()
            .all(|&k| input.f(k, 0.) == 0. || input.f(k, 0.) == a.f(k, 0.))
            && ["top", "bottom", "left", "right"]
                .iter()
                .all(|&k| input["crop"].f(k, 0.) == 0.),
        "已调整分辨率、帧率或裁剪"
    );
    Ok(())
}
struct Checked {
    first: String,
    frames: i64,
    audio_rate: i64,
    start: i64,
    end: i64,
}
fn unavailable(v: &mut V, err: anyhow::Error) {
    v["eligible"] = json!(false);
    v["copied"] = json!(false);
    v["reason"] = json!(err.to_string().chars().take(145).collect::<String>());
}
pub(crate) fn attach(out: &mut V, details: V) {
    if !details.is_object() {
        return;
    }
    out["message"] = json!(if details.b("copied") {
        format!(
            "无损快剪 · {} 帧 · 原片 {}–{} ms",
            details["frames"], details["start"], details["end"]
        )
    } else {
        format!("已精确编码 · {}", details.s("reason"))
    });
    out["quickCut"] = details;
}
impl Engine {
    fn boundary(&self, file: &Path, at: i64, c: &Cancel) -> Result<(i64, String)> {
        let mut cmd = self.runtime.ff("ffprobe", c)?;
        let bytes = capture(
            cmd.args([
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-select_streams",
                "V:0",
                "-read_intervals",
                &format!("{}%+#1", secs(at)),
                "-show_packets",
                "-show_data_hash",
                "sha256",
                "-show_entries",
                "packet=pts_time,flags,data_hash",
                "-of",
                "json",
            ])
            .arg(file),
            &[],
            c,
            25,
            262144,
        )?;
        let data: V = serde_json::from_slice(&bytes)?;
        let p = &data["packets"][0];
        ensure!(
            p.s("flags").contains('K') && !p.s("flags").contains('D'),
            "无法定位独立关键帧"
        );
        Ok((
            ms(p, "pts_time")?.round() as i64,
            p.field("data_hash")?.into(),
        ))
    }
    fn check_copy(&self, a: &V, input: &V, report: &mut V, c: &Cancel) -> Result<Checked> {
        let (start, end) = selection(input, a.n("duration", 0))?;
        *report = json!({"start":start,"end":end});
        compatible(a, input)?;
        let src = self.live(a)?;
        let data = self.probe_raw(&src, c)?;
        let video = stream(&data, "video").context("缺少画面")?;
        ensure!(
            data["format"]
                .s("format_name")
                .split(',')
                .any(|k| k == "mp4")
                && ms(video, "start_time")?.abs() < 0.51
                && ms(&data["format"], "start_time")?.abs() < 0.51,
            "封装或初始时间不兼容"
        );
        let audio_rate = if let Some(s) = stream(&data, "audio") {
            let rate = s.s("sample_rate").parse::<i64>().unwrap_or(0);
            ensure!(
                s["codec_name"] == "aac"
                    && matches!(rate, 44100 | 48000)
                    && (1..=2).contains(&s.n("channels", 0))
                    && ms(s, "start_time")?.abs() < 0.51
                    && ms(s, "duration")? >= end as f64 - 25.,
                "需要起点一致的 44.1 或 48 kHz 单声道或双声道 AAC"
            );
            rate
        } else {
            0
        };
        ensure!((audio_rate > 0) == a.b("audio"), "音轨记录不一致");
        let (actual, first) = self.boundary(&src, start, c)?;
        report["previousKey"] = json!(actual);
        ensure!(actual == start, "入点未对齐关键帧");
        if end != a.n("duration", 0) {
            let (last, _) = self.boundary(&src, end, c)?;
            report["previousEndKey"] = json!(last);
            ensure!(last == end, "出点未对齐关键帧或片尾");
        } else {
            ensure!(
                (ms(video, "duration")? - end as f64).abs() <= 1.,
                "音视频片尾不齐"
            )
        }
        let fps = a.f("fps", 0.);
        let frames = ((end - start) as f64 * fps / 1000.).round() as i64;
        ensure!(
            frames > 0 && (frames as f64 * 1000. / fps - (end - start) as f64).abs() <= 1.,
            "选区与整帧不符"
        );
        report["frames"] = json!(frames);
        report["eligible"] = json!(true);
        Ok(Checked {
            first,
            frames,
            audio_rate,
            start,
            end,
        })
    }
    pub fn copy_eligibility(&self, input: &V) -> Result<V> {
        let a = self.asset(input.s("source"))?;
        ensure!(a["sha"] == input["sha"], "素材版本有变化");
        selection(input, a.n("duration", 0))?;
        let c = Cancel::new();
        let _slot = self.jobs.enter(Lane::Thumbnail, &c)?;
        let mut report = V::Null;
        if let Err(e) = self.check_copy(&a, input, &mut report, &c) {
            unavailable(&mut report, e)
        }
        Ok(report)
    }
    fn remux(&self, a: &V, check: Checked, out: &Path, c: &Cancel) -> Result<f64> {
        let Checked {
            first,
            frames,
            audio_rate,
            start,
            end,
        } = check;
        let span = end - start;
        let src = self.live(a)?;
        // ffmpeg's -t compares decode timestamps. With B frames it can
        // include packets from the next GOP. Drop at the exact frame count.
        // Exclude AAC packets past the out-point and complete pre-roll
        // packets, retaining a single overlapping/priming access unit.
        let video = format!("noise=drop=gte(n\\,{frames})");
        let audio = format!(
            "noise=drop=lte((pts+duration)*tb\\,-0.00001)+gt((pts+duration)*tb\\,{:.6})",
            span as f64 / 1000. + 0.00001
        );
        let mut cmd = self.ffmpeg(c)?;
        cmd.args([
            "-xerror",
            "-protocol_whitelist",
            "file",
            "-ss",
            &secs(start),
            "-i",
        ])
        .arg(&src)
        .args([
            "-t",
            &secs(span),
            "-map",
            "0:V:0",
            "-map",
            "0:a:0?",
            "-c",
            "copy",
            "-bsf:v",
            &video,
        ]);
        if audio_rate > 0 {
            cmd.args(["-bsf:a", &audio]);
        }
        capture(
            cmd.args([
                "-map_metadata",
                "-1",
                "-map_chapters",
                "-1",
                "-avoid_negative_ts",
                "disabled",
                "-movflags",
                "+faststart",
            ])
            .arg(out),
            &[],
            c,
            7200,
            65536,
        )
        .context("当前封装或组件不支持直接复制")?;
        let raw = self.probe_raw(out, c)?;
        let v = stream(&raw, "video").context("复制后缺少画面")?;
        let (actual, hash) = self.boundary(out, 0, c)?;
        ensure!(
            actual == 0
                && hash == first
                && ms(v, "start_time")?.abs() < 0.51
                && v["codec_name"] == a["codec"]
                && v["width"] == a["width"]
                && v["height"] == a["height"],
            "复制后首帧或规格不一致"
        );
        ensure!(
            v.s("nb_frames").parse::<i64>().ok() == Some(frames)
                && (ms(v, "duration")? - span as f64).abs() <= 1.1
                && (ms(&raw["format"], "duration")? - span as f64).abs() <= 1.1,
            "复制后帧数或时长不符"
        );
        let mut short = 0.;
        if audio_rate > 0 {
            let s = stream(&raw, "audio").context("复制后缺少声音")?;
            short = span as f64 - ms(s, "duration")?;
            ensure!(
                s["codec_name"] == "aac"
                    && ms(s, "start_time")?.abs() < 0.51
                    && short >= -0.51
                    && short <= 1024000. / audio_rate as f64 + 1.,
                "复制后音画边界不一致"
            );
        }
        self.decode_check(out, c)
            .context("复制结果未通过严格解码")?;
        Ok(short)
    }

    pub(crate) fn try_copy(&self, a: &V, input: &V, out: &Path, c: &Cancel) -> Result<V> {
        if !input.b("quickCut") {
            return Ok(V::Null);
        }
        let mut report = json!({});
        let run = self
            .check_copy(a, input, &mut report, c)
            .and_then(|check| self.remux(a, check, out, c));
        c.check()?;
        match run {
            Ok(ms) => {
                report["copied"] = json!(true);
                report["audioTailMs"] = json!((ms * 1000.).round() / 1000.);
            }
            Err(e) => unavailable(&mut report, e),
        }
        Ok(report)
    }
}
