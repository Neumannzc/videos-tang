//! Fast path for clips that can stay in YUV. All segment edges are projected
//! from the absolute composition clock to avoid accumulating partial frames.
use crate::{
    common::*,
    process::{capture, pipe},
    render::{count, maps, video_args, Encoder, Renderer},
    studio,
};
use std::process::Command;
pub struct Part {
    clip: String,
    file: PathBuf,
    seek: f64,
    frames: i64,
    filter: String,
    source: String,
}
fn simple(i: &V, a: &V) -> bool {
    let grade = &i["grade"];
    i["kind"] == "video"
        && !a.b("variable")
        && (1.0..=120.).contains(&a.f("fps", 0.))
        && matches!(
            a.s("codec"),
            "h264" | "hevc" | "mpeg4" | "av1" | "mpeg2video" | "vp9" | "vp8"
        )
        && i.f("speed", 1.) == 1.
        && i.f("endSpeed", 1.) == 1.
        && !i.b("freeze")
        && !i.b("backdrop")
        && i.arr("keys").is_empty()
        && ["x", "y", "angle"].iter().all(|k| i.f(k, 0.) == 0.)
        && i.f("scale", 100.) == 100.
        && i.f("opacity", 100.) == 100.
        && i["mask"]["type"] == "none"
        && i["intro"] == "cut"
        && i["outro"] == "cut"
        && grade.f("saturation", 100.) == 100.
        && [
            "light",
            "contrast",
            "warmth",
            "hue",
            "shadows",
            "highlights",
            "blur",
        ]
        .iter()
        .all(|k| grade.f(k, 0.) == 0.)
}
fn centred(src: i64, dst: i64, factor: f64) -> Option<(i64, i64, i64)> {
    if src % 2 != 0 {
        return None;
    }
    let first = (((src as f64 - dst as f64 / factor) / 4.).floor() as i64 * 2).max(0);
    for offset in ((first - 32).max(0)..=first).rev().step_by(2) {
        let length = src - 2 * offset;
        let scaled = dst + 4 * ((length as f64 * factor - dst as f64) / 4.).round() as i64;
        if scaled > dst + 192 {
            break;
        }
        if scaled >= dst && (scaled as f64 - length as f64 * factor).abs() < 0.01 {
            return Some((offset, length, scaled));
        }
    }
    None
}
fn picture(f: &V, s: &V, i: &V, a: &V) -> Option<Vec<String>> {
    let (w, h) = (s.n("width", 0), s.n("height", 0));
    let c = &i["crop"];
    let (aw, ah) = (a.f("width", 0.), a.f("height", 0.));
    let (left, top) = (c.f("left", 0.) * aw / 100., c.f("top", 0.) * ah / 100.);
    let (sw, sh) = (
        aw * (100. - c.f("left", 0.) - c.f("right", 0.)) / 100.,
        ah * (100. - c.f("top", 0.) - c.f("bottom", 0.)) / 100.,
    );
    let cover = i["fit"] == "cover";
    let contain = i["fit"] == "contain";
    let factor = if cover {
        (w as f64 / sw).max(h as f64 / sh)
    } else {
        (w as f64 / sw).min(h as f64 / sh)
    };
    let (cw, ch) = if cover {
        (w as f64 / factor, h as f64 / factor)
    } else {
        (sw, sh)
    };
    let (dw, dh) = if contain {
        (
            2 * ((sw * factor / 2.).round() as i64).max(1),
            2 * ((sh * factor / 2.).round() as i64).max(1),
        )
    } else {
        (w, h)
    };
    let (cx, cy) = (left + (sw - cw) * 0.5, top + (sh - ch) * 0.5);
    if cw < 2. || ch < 2. || [left, top, sw, sh].iter().any(|n| n.fract() != 0.) {
        return None;
    }
    let moves = |x: f64, length: f64, dest: i64| {
        let delta = x.round() - x;
        delta.abs().max((delta + length.round() - length).abs()) * dest as f64 / length > 0.500001
    };
    let mut filters = vec![];
    let (mut zw, mut zh) = (dw, dh);
    if moves(cx, cw, dw) || moves(cy, ch, dh) {
        if !cover || sw != aw || sh != ah {
            return None;
        }
        let (x, dx, zx) = centred(sw as i64, w, factor)?;
        let (y, dy, zy) = centred(sh as i64, h, factor)?;
        if zx * zy > 16777216 {
            return None;
        }
        filters.push(format!("crop={dx}:{dy}:{x}:{y}:exact=1"));
        zw = zx;
        zh = zy;
    } else if cw.round() != aw || ch.round() != ah {
        filters.push(format!(
            "crop={}:{}:{}:{}:exact=1",
            cw.round(),
            ch.round(),
            cx.round(),
            cy.round()
        ));
    }
    let odd = (w - dw) % 4 != 0 || (h - dh) % 4 != 0;
    // Raw frame pipes carry no range metadata, and an MP4 assembled from
    // preview segments has one set of stream parameters. Normalize at the
    // scale step, while FFmpeg can still read each input's actual range.
    filters.push(format!(
        "scale={zw}:{zh}:flags=bicubic:out_range=tv,setsar=1,format={}",
        if odd { "yuv444p" } else { "yuv420p" }
    ));
    if zw != dw || zh != dh {
        filters.push(format!(
            "crop={dw}:{dh}:{}:{}",
            (zw - dw) / 2,
            (zh - dh) / 2
        ));
    }
    if i.b("flipX") {
        filters.push("hflip".into());
    }
    if i.b("flipY") {
        filters.push("vflip".into());
    }
    if dw != w || dh != h {
        filters.push(format!(
            "pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=0x{}",
            &f.s("background")[1..]
        ));
    }
    if odd {
        filters.push("format=yuv420p".into());
    }
    Some(filters)
}
pub fn plan(r: &Renderer, f: &V, s: &V) -> Result<Option<Vec<Part>>> {
    let fps = s.f("fps", 30.);
    let start = s.n("start", 0);
    let end = s.n("end", 0);
    let total = count(end - start, fps);
    let mut cuts = vec![];
    for i in f.arr("items") {
        if studio::at_end(i) <= start || i.n("start", 0) >= end || i["kind"] == "audio" {
            continue;
        }
        let t = f
            .arr("tracks")
            .iter()
            .find(|tr| tr["id"] == i["track"])
            .unwrap();
        if t.b("hidden") {
            continue;
        }
        let Some(a) = r.sources.get(i.s("asset")) else {
            return Ok(None);
        };
        if !simple(i, &a.meta) {
            return Ok(None);
        }
        let from = count(i.n("start", 0) - start, fps);
        let to = count(studio::at_end(i) - start, fps).min(total);
        if from < to {
            cuts.push((from, to, i, a));
        }
    }
    cuts.sort_by_key(|v| v.0);
    if cuts.is_empty() || cuts.len() > 500 || cuts.last().unwrap().1 != total {
        return Ok(None);
    }
    let bytes = s.n("width", 0) * s.n("height", 0) * 3 / 2;
    let mut cursor = 0;
    let mut parts = vec![];
    for (from, to, i, a) in cuts {
        if from != cursor {
            return Ok(None);
        }
        cursor = to;
        let rate = a.meta.f("fps", 0.);
        let Some(transform) = picture(f, s, i, &a.meta) else {
            return Ok(None);
        };
        if (fps - rate).abs() > 1e-7 && (fps.fract() != 0. || rate.fract() != 0.) {
            return Ok(None);
        }
        let reverse = i.b("reverse");
        let index = |n: i64| {
            let ms = (start - i.n("start", 0)) as f64 + n as f64 * 1000. / fps;
            let t = studio::source(i, ms) - if reverse { 0.001 } else { 0. };
            t.clamp(0., a.meta.f("duration", 1.) - 1.) * rate / 1000.
        };
        let cap = (((80. * 1048576. / bytes as f64 - 1.) * fps / rate).floor() as i64).max(1);
        let block = if reverse { cap } else { to - from };
        for first in (from..to).step_by(block as usize) {
            if parts.len() > 4000 {
                return Ok(None);
            }
            let last = (first + block).min(to) - 1;
            let frames = last + 1 - first;
            let initial = index(first);
            let k = (initial + 1e-7).floor() as i64;
            let z = (index(last) + 1e-7).floor() as i64;
            let low = k.min(z);
            let high = k.max(z);
            let anchor = (low - (rate * 0.25).ceil() as i64).max(0);
            let mut filters=vec![format!("fps={rate}:start_time=0:round=near:eof_action=pass,tpad=stop_mode=clone:stop={},trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS",high-anchor+1,low-anchor,high-anchor+1)];
            filters.extend(transform.clone());
            if reverse {
                filters.push("reverse,setpts=PTS-STARTPTS".into());
            }
            if (fps - rate).abs() > 1e-7 {
                let phase = if reverse {
                    (k + 1) as f64 - initial
                } else {
                    initial - k as f64
                };
                let shift = (phase * 1e6 / rate).round() as i64 + if reverse { -1 } else { 1 };
                filters.push(format!("settb=AVTB,setpts=PTS-({shift}),fps={fps}:start_time=0:round=up:eof_action=pass"));
            }
            filters.push(format!(
                "tpad=stop_mode=clone:stop={frames},trim=end_frame={frames},setpts=PTS-STARTPTS"
            ));
            parts.push(Part {
                clip: i.s("id").to_owned(),
                file: a.path.clone(),
                source: a.meta.s("sha").to_string(),
                seek: (anchor as f64 / rate - 0.00001).max(0.),
                frames,
                filter: filters.join(","),
            });
        }
    }
    Ok(Some(parts))
}
fn input(cmd: &mut Command, p: &Part) {
    cmd.args(["-protocol_whitelist", "file"]);
    if p.seek > 0. {
        cmd.args(["-ss", &format!("{:.7}", p.seek)]);
    }
    cmd.arg("-i").arg(&p.file);
}
fn single(
    r: &Renderer,
    p: &Part,
    s: &V,
    audio: Option<&Path>,
    out: &Path,
    hw: bool,
    preview: bool,
) -> Result<()> {
    let mut cmd = r.ff();
    input(&mut cmd, p);
    maps(&mut cmd, s, audio);
    video_args(&mut cmd, s, hw, preview);
    capture(
        cmd.args(["-vf", &p.filter, "-fps_mode", "passthrough"])
            .arg(out),
        &[],
        &r.cancel,
        21600,
        8192,
    )?;
    Ok(())
}
pub(crate) fn visibility(stats: &mut V, parts: &[Part], s: &V) {
    if !s.b("recordVisibility") {
        return;
    }
    // A direct plan contains only opaque, non-overlapping video and
    // actual frame intervals. Reverse clips may span multiple blocks.
    let mut cursor = 0i64;
    let mut seen = std::collections::BTreeMap::new();
    for part in parts {
        if part.frames > 0 {
            seen.entry(&part.clip).or_insert(cursor);
        }
        cursor += part.frames;
    }
    stats["firstVisibleFrames"] = json!(seen);
}
pub fn export(
    r: &Renderer,
    parts: &[Part],
    s: &V,
    audio: Option<&Path>,
    out: &Path,
    hw: bool,
) -> Result<V> {
    let report = |engine: &str| {
        let mut stats = json!({"engine":engine,"segments":parts.len()});
        visibility(&mut stats, parts, s);
        stats
    };
    if parts.len() == 1 {
        single(r, &parts[0], s, audio, out, hw, false)?;
        return Ok(report("ffmpeg"));
    }
    let mut enc = Encoder::new(r, s, "yuv420p", audio, out, hw, false)?;
    for part in parts {
        let mut cmd = r.ff();
        input(&mut cmd, part);
        cmd.args([
            "-map",
            "0:V:0",
            "-an",
            "-sn",
            "-vf",
            &part.filter,
            "-threads",
            "1",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "pipe:1",
        ]);
        let mut written = 0;
        pipe(&mut cmd, &[], &r.cancel, 21600, 0, |bytes| {
            written += bytes.len() as i64;
            enc.send(bytes, &r.cancel)
        })?;
        ensure!(
            written == s.n("width", 0) * s.n("height", 0) * 3 / 2 * part.frames,
            "快速解码帧数不完整"
        );
    }
    enc.finish(&r.cancel)?;
    Ok(report("yuv"))
}
pub fn cached(
    r: &Renderer,
    key: &str,
    n: usize,
    build: impl FnOnce(&Path) -> Result<()>,
) -> Result<bool> {
    r.cancel.check()?;
    let file = inside(&r.cache, format!("{key}.mp4"))?;
    let info = inside(&r.cache, format!("{key}.video.json"))?;
    let part = r.dir.join(format!("part_{n:05}.mp4"));
    if part.is_file() {
        fs::remove_file(&part)?;
    }
    if let Ok(state) = read_json(&info) {
        if fs::symlink_metadata(&file)
            .is_ok_and(|m| m.is_file() && m.len() == state.n("size", 0) as u64)
            && copy_hash(&file, None, &r.cancel)? == state.s("hash")
        {
            if fs::hard_link(&file, &part).is_err() {
                fs::copy(&file, &part)?;
            }
            return Ok(true);
        }
    }
    build(&part)?;
    let tmp = Stage::tracked(&r.cache, "segments")?;
    let stage = tmp.0.join("segment.mp4");
    if fs::hard_link(&part, &stage).is_err() {
        fs::copy(&part, &stage)?;
    }
    let stat = open_regular(&stage)?.metadata()?;
    ensure!(stat.len() > 128, "分段预览不完整");
    let hash = copy_hash(&stage, None, &r.cancel)?;
    fs::rename(&stage, &file)?;
    save(&info, &json!({"size":stat.len(),"hash":hash}))?;
    Ok(false)
}
pub fn join_parts(
    r: &Renderer,
    frames: &[i64],
    s: &V,
    sound: Option<&Path>,
    out: &Path,
) -> Result<()> {
    let mut lines = String::from("ffconcat version 1.0\n");
    let mut total = 0;
    let mut stop = 0;
    for (n, &count) in frames.iter().enumerate() {
        total += count;
        let end = (total as f64 * 1000000. / s.f("fps", 30.)).round() as i64;
        let duration = (end - stop) as f64 / 1000000.;
        lines.push_str(&format!("file part_{n:05}.mp4\nduration {duration:.6}\n"));
        stop = end;
    }
    let list = r.dir.join("concat.txt");
    atomic(&list, lines.as_bytes())?;
    let mut cmd = r.ff();
    cmd.args([
        "-protocol_whitelist",
        "file",
        "-f",
        "concat",
        "-safe",
        "1",
        "-i",
    ])
    .arg(&list);
    maps(&mut cmd, s, sound);
    cmd.args([
        "-c:v",
        "copy",
        "-movflags",
        "+faststart",
        "-video_track_timescale",
        "90000",
    ])
    .arg(out);
    capture(&mut cmd, &[], &r.cancel, 7200, 8192)?;
    Ok(())
}
pub fn preview(
    r: &Renderer,
    parts: &[Part],
    s: &V,
    audio: Option<&Path>,
    out: &Path,
    hw: bool,
) -> Result<V> {
    let mut hits = 0;
    let mut frames = vec![];
    let tool = hash_file(&r.ffmpeg)?;
    for (index, part) in parts.iter().enumerate() {
        let key = sha(serde_json::to_vec(&(
            "preview-yuv/3",
            VERSION,
            &tool,
            &part.source,
            &part.filter,
            part.seek.to_bits(),
            part.frames,
            hw,
            fields(s, &["fps", "width", "height", "codec", "bitrate"]),
        ))?);
        let hit = cached(r, &key, index, |dest| {
            single(r, part, s, None, dest, hw, true)
        })?;
        hits += usize::from(hit);
        frames.push(part.frames);
    }
    join_parts(r, &frames, s, audio, out)?;
    let mut stats = json!({"hits":hits,"segments":parts.len(),"engine":"ffmpeg-segments"});
    visibility(&mut stats, parts, s);
    Ok(stats)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clock() {
        assert_eq!(count(999, 30.), 30);
        assert_eq!(count(1000, 30.), 30);
        assert_eq!(count(1001, 30.), 31);
        let ends = (1..=10)
            .map(|n| count(987 * n, 29.97) - count(987 * (n - 1), 29.97))
            .sum::<i64>();
        assert_eq!(ends, count(9870, 29.97));
    }
    #[test]
    fn centered() {
        assert_eq!(centred(1920, 540, 960. / 1080.).unwrap().2 % 4, 0);
    }
}
