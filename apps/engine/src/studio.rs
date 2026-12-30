//! Canonical millisecond edit model. The encoder and editor use this same
//! integration for rate ramps, in-points, key curves and split transitions.
use crate::common::*;
use std::collections::{HashMap, HashSet};
pub fn at_end(i: &V) -> i64 {
    i.n("start", 0) + i.n("length", 0)
}
pub fn duration(f: &V) -> i64 {
    f.arr("items").iter().map(at_end).max().unwrap_or(0)
}
pub fn span(i: &V) -> f64 {
    if i.b("freeze") {
        0.
    } else {
        i.f("length", 0.) * (i.f("speed", 1.) + i.f("endSpeed", 1.)) / 2.
    }
}
pub fn source(i: &V, at: f64) -> f64 {
    let l = i.f("length", 1.);
    let t = at.clamp(0., l);
    let v = i.f("speed", 1.);
    let travel = t * (v + 0.5 * (i.f("endSpeed", 1.) - v) * t / l);
    (i.f("offset", 0.)
        + if i.b("freeze") {
            0.
        } else if i.b("reverse") {
            span(i) - travel
        } else {
            travel
        })
    .max(0.)
}
pub fn position(i: &V, ms: f64) -> f64 {
    let (mut lo, mut hi) = (0., i.f("length", 0.));
    for _ in 0..36 {
        let t = (lo + hi) * 0.5;
        if (source(i, t) < ms) != i.b("reverse") {
            lo = t
        } else {
            hi = t
        }
    }
    (lo + hi) * 0.5
}
pub fn tween(i: &V, at: f64, key: &str, d: f64) -> f64 {
    let list = i.arr("keys");
    if list.is_empty() {
        return i.f(key, d);
    }
    let n = list.partition_point(|k| k.f("at", 0.) <= at);
    if n == 0 {
        return list[0].f(key, d);
    }
    let a = &list[n - 1];
    let x = a.f(key, d);
    if n == list.len() || a["ease"] == "hold" {
        return x;
    }
    let b = &list[n];
    let mut t = (at - a.f("at", 0.)) / (b.f("at", 0.) - a.f("at", 0.));
    if a["ease"] == "smooth" {
        let start = a["curve"][0].as_f64().unwrap_or(0.);
        let delta = a["curve"][1].as_f64().unwrap_or(1.) - start;
        let smooth = |h: f64| h * (6. * start * (1. - start) + h * (3. - 6. * start - 2. * h));
        t = smooth(delta * t) / smooth(delta);
    }
    ((x + (b.f(key, d) - x) * t) * 1e4).round() * 1e-4
}
pub fn kind(a: &V) -> &'static str {
    if picture(Path::new(a.s("file"))) {
        "image"
    } else if a.n("width", 0) > 0 {
        "video"
    } else {
        "audio"
    }
}
pub fn new_track(k: &str, name: &str) -> V {
    json!({"id":uid(),"name":name,"kind":k,"hidden":false,"locked":false,"muted":false,"gain":100})
}
pub fn project(name: &str, w: i64, h: i64, fps: f64) -> V {
    let t = now();
    json!({"schema":1,"id":uid(),"name":name,"revision":0,"created":t,"updated":t,"width":w,"height":h,
  "fps":fps,"background":"#000000","tracks":[new_track("video","主视频"),new_track("video","叠加画面"),
  new_track("text","字幕"),new_track("audio","旁白"),new_track("audio","配乐")],"items":[],"markers":[],"note":""})
}
pub fn item(track: &str, start: i64, length: i64, asset: Option<&V>) -> V {
    let mut v = json!({"id":uid(),"track":track,"kind":"text","name":"文字","start":start,"length":length,"offset":0,
  "speed":1,"endSpeed":1,"reverse":false,"freeze":false,"silent":false,"duck":false,
  "fadeIn":0,"fadeOut":0,"fit":"contain","flipX":false,"flipY":false,"backdrop":false,
  "crop":{"top":0,"left":0,"right":0,"bottom":0},
  "mask":{"type":"none","cx":50,"cy":50,"w":60,"h":60,"invert":false,"soft":0,"points":[[10,10],[90,10],[90,90],[10,90]]},
  "grade":{"light":0,"contrast":0,"saturation":100,"warmth":0,"hue":0,"shadows":0,"highlights":0,"blur":0},
  "keys":[],"x":0,"y":0,"angle":0,"scale":100,"opacity":100,"gain":100,"intro":"cut","introMs":450,"outro":"cut","outroMs":450,
  "text":"","style":{"size":5,"font":"sans","color":"#ffffff","edge":"#111827","stroke":5,"background":"#07101f","box":0,"bold":true,"italic":false,"align":"center","shadow":true}});
    if let Some(a) = asset {
        merge(
            &mut v,
            json!({"asset":a["id"],"sha":a["sha"],"kind":kind(a),"name":a["title"]}),
        );
    }
    v
}
pub fn subtitle(i: &V) -> bool {
    i["kind"] == "text"
        && match i["textRole"].as_str() {
            Some(role) => role == "subtitle",
            // Recognize the built-in title style used before roles existed.
            None => {
                !(i["y"] == -28
                    && i["style"]["size"] == 6
                    && i["style"]["box"] == 48
                    && i["start"] == 0)
            }
        }
}
pub fn caption(f: &mut V, from: i64, to: i64, label: &str) -> Result<()> {
    if label.trim().is_empty() || to <= from {
        return Ok(());
    }
    let mut target = f
        .arr("tracks")
        .iter()
        .find(|t| {
            t["kind"] == "text"
                && !t.b("locked")
                && !f
                    .arr("items")
                    .iter()
                    .any(|i| i["track"] == t["id"] && at_end(i) > from && i.n("start", 0) < to)
        })
        .map(|t| t.s("id").to_string());
    if target.is_none() {
        ensure!(f.arr("tracks").len() < 32, "字幕可用轨道不足");
        let tr = new_track("text", "字幕");
        target = Some(tr.s("id").into());
        f["tracks"].as_array_mut().unwrap().push(tr);
    }
    f["items"]
        .as_array_mut()
        .unwrap()
        .push(subtitle_item(&target.unwrap(), from, to, label));
    Ok(())
}
pub(crate) fn subtitle_item(track: &str, from: i64, to: i64, label: &str) -> V {
    let mut i = item(track, from, to - from, None);
    merge(
        &mut i,
        json!({"textRole":"subtitle","y":35,"name":label.chars().take(48).collect::<String>(),"text":label}),
    );
    i
}
pub fn range(v: &V, k: &str, lo: f64, hi: f64) -> Result<f64> {
    let x = v[k].as_f64().with_context(|| format!("{k} 需要数值"))?;
    ensure!(x >= lo && x <= hi && x.is_finite(), "{k} 超出可用范围");
    Ok(x)
}
fn string(v: &V, k: &str, n: usize) -> Result<()> {
    ensure!(
        v[k].as_str()
            .is_some_and(|s| s.chars().count() <= n && !s.contains('\0')),
        "{k} 文本无效"
    );
    Ok(())
}
fn switches(v: &V, keys: &[&str]) -> Result<()> {
    for k in keys {
        ensure!(v[*k].is_boolean(), "{k} 需要开关值")
    }
    Ok(())
}
pub fn color(s: &str) -> Result<[u8; 3]> {
    ensure!(
        s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|x| x.is_ascii_hexdigit()),
        "需要六位颜色值"
    );
    Ok([
        u8::from_str_radix(&s[1..3], 16)?,
        u8::from_str_radix(&s[3..5], 16)?,
        u8::from_str_radix(&s[5..], 16)?,
    ])
}
fn pose(i: &V) -> Result<()> {
    for (k, a, b) in [
        ("x", -300., 300.),
        ("y", -300., 300.),
        ("scale", 0.1, 1600.),
        ("angle", -3600., 3600.),
        ("opacity", 0., 100.),
        ("gain", 0., 400.),
    ] {
        range(i, k, a, b)?;
    }
    Ok(())
}
pub fn crop(c: &V) -> Result<()> {
    for k in ["left", "right", "top", "bottom"] {
        range(c, k, 0., 99.)?;
    }
    ensure!(
        c.f("left", 0.) + c.f("right", 0.) < 100. && c.f("top", 0.) + c.f("bottom", 0.) < 100.,
        "裁剪后画面为空"
    );
    Ok(())
}
fn validate_item(i: &V) -> Result<()> {
    id(i.s("id"))?;
    id(i.s("track"))?;
    ensure!(
        matches!(i.s("kind"), "text" | "video" | "audio" | "image"),
        "媒体类型无效"
    );
    if i["kind"] != "text" {
        id(i.s("asset"))?;
        ensure!(
            i.s("sha").len() == 64 && i.s("sha").bytes().all(|c| c.is_ascii_hexdigit()),
            "素材版本无效"
        );
    }
    string(i, "name", 512)?;
    string(i, "text", 6000)?;
    ensure!(
        i.get("textRole").is_none() || matches!(i.s("textRole"), "title" | "subtitle" | "text"),
        "文字用途无效"
    );
    i.range("start", -1, 0, 86400000)?;
    i.range("length", 0, 1, 86400000)?;
    ensure!(at_end(i) <= 86400000, "时间线不能超过 24 小时");
    range(i, "offset", 0., 864000000.)?;
    range(i, "speed", 0.125, 8.)?;
    range(i, "endSpeed", 0.125, 8.)?;
    pose(i)?;
    switches(
        i,
        &[
            "freeze", "reverse", "silent", "flipX", "flipY", "backdrop", "duck",
        ],
    )?;
    ensure!(
        matches!(i.s("fit"), "contain" | "cover" | "stretch"),
        "填充模式无效"
    );
    crop(&i["crop"])?;
    let grade = &i["grade"];
    for k in ["light", "warmth", "highlights", "shadows"] {
        range(grade, k, -100., 100.)?;
    }
    range(grade, "saturation", 0., 300.)?;
    range(grade, "contrast", -100., 200.)?;
    range(grade, "hue", -180., 180.)?;
    range(grade, "blur", 0., 60.)?;
    let m = &i["mask"];
    switches(m, &["invert"])?;
    ensure!(
        matches!(m.s("type"), "none" | "rect" | "circle" | "polygon"),
        "无效蒙版"
    );
    for k in ["cx", "cy"] {
        range(m, k, 0., 100.)?;
    }
    for k in ["w", "h"] {
        range(m, k, 0.1, 200.)?;
    }
    range(m, "soft", 0., 50.)?;
    ensure!(
        (3..=80).contains(&m.arr("points").len()),
        "蒙版顶点数量无效"
    );
    for p in m.arr("points") {
        ensure!(
            p.as_array().is_some_and(|l| l.len() == 2
                && l.iter()
                    .all(|v| v.as_f64().is_some_and(|n| (0.0..=100.).contains(&n)))),
            "顶点无效"
        );
    }
    let s = &i["style"];
    switches(s, &["bold", "italic", "shadow"])?;
    for k in ["color", "edge", "background"] {
        color(s.s(k))?;
    }
    range(s, "size", 0.2, 80.)?;
    range(s, "box", 0., 100.)?;
    range(s, "stroke", 0., 40.)?;
    ensure!(
        matches!(s.s("font"), "sans" | "serif" | "mono" | "wen")
            && matches!(s.s("align"), "left" | "center" | "right"),
        "样式无效"
    );
    for x in ["intro", "outro"] {
        ensure!(
            matches!(
                i.s(x),
                "cut" | "fade" | "dissolve" | "wipe" | "slide" | "zoom" | "flash"
            ),
            "转场无效"
        );
    }
    for (k, off) in [
        ("introMs", "introAt"),
        ("outroMs", "outroAt"),
        ("fadeIn", "fadeInAt"),
        ("fadeOut", "fadeOutAt"),
    ] {
        let n = if k.starts_with("fade") {
            range(i, k, 0., 86400000.)?
        } else {
            range(i, k, 1., 60000.)?
        };
        if i.get(off).is_some() {
            i.range(off, 0, 0, n as i64)?;
        }
    }
    ensure!(
        i["keys"].is_array() && i.arr("keys").len() <= 2048,
        "关键帧无效"
    );
    let mut last = -1;
    for k in i.arr("keys") {
        pose(k)?;
        last = k.range("at", -1, last + 1, i.n("length", 0))?;
        ensure!(
            matches!(k.s("ease"), "linear" | "smooth" | "hold"),
            "关键帧插值无效"
        );
        if k.get("curve").is_some() {
            let a = k["curve"][0].as_f64().unwrap_or(-1.);
            let b = k["curve"][1].as_f64().unwrap_or(-1.);
            ensure!(
                k.arr("curve").len() == 2 && k["ease"] == "smooth" && a >= 0. && a < b && b <= 1.,
                "曲线限定范围无效"
            )
        }
    }
    Ok(())
}
pub fn dimensions(f: &V) -> Result<()> {
    let w = f.range("width", 0, 64, 7680)?;
    let h = f.range("height", 0, 64, 7680)?;
    range(f, "fps", 1., 120.)?;
    ensure!(
        w % 2 == 0 && h % 2 == 0 && w * h <= 16777216,
        "画布宽高必须为偶数，每帧不超过 1677 万像素"
    );
    Ok(())
}
pub fn validate(f: &V) -> Result<()> {
    id(f.s("id"))?;
    ensure!(
        f["schema"] == 1 && text(f.s("name"), 80)? == f.s("name"),
        "工程格式错误"
    );
    for k in ["revision", "created", "updated"] {
        f.range(k, -1, 0, 9007199254740991)?;
    }
    string(f, "note", 2048)?;
    color(f.s("background"))?;
    dimensions(f)?;
    ensure!(
        (1..=32).contains(&f.arr("tracks").len())
            && f["items"].is_array()
            && f.arr("items").len() <= 10000,
        "工程最多 32 条轨道和 10000 个片段"
    );
    let mut known = HashSet::new();
    let mut tracks = HashMap::new();
    for t in f.arr("tracks") {
        let k = id(t.s("id"))?;
        string(t, "name", 96)?;
        if t.get("transitionFor").is_some() {
            id(t.s("transitionFor"))?;
        }
        ensure!(
            matches!(t.s("kind"), "audio" | "video" | "text") && known.insert(k),
            "轨道编号或类型无效"
        );
        switches(t, &["locked", "hidden", "muted"])?;
        range(t, "gain", 0., 400.)?;
        tracks.insert(k, (t.s("kind"), Vec::new()));
    }
    for i in f.arr("items") {
        validate_item(i)?;
        let (kind, pieces) = tracks.get_mut(i.s("track")).context("轨道不存在")?;
        let lane = if i["kind"] == "image" {
            "video"
        } else {
            i.s("kind")
        };
        ensure!(
            *kind == lane && known.insert(i.s("id")),
            "片段编号重复或与轨道不匹配"
        );
        pieces.push((i.n("start", 0), at_end(i)));
    }
    for (_, items) in tracks.values_mut() {
        items.sort_unstable();
        ensure!(
            items.windows(2).all(|w| w[0].1 <= w[1].0),
            "同轨片段不能重叠"
        );
    }
    ensure!(
        f["markers"].is_array() && f.arr("markers").len() <= 10000,
        "标记无效"
    );
    for m in f.arr("markers") {
        m.range("at", -1, 0, 86400000)?;
        string(m, "name", 128)?;
    }
    ensure!(
        serde_json::to_vec(f)?.len() <= 24 * 1024 * 1024,
        "工程过大，请拆分"
    );
    Ok(())
}
pub fn validate_source(i: &V, a: &V) -> Result<()> {
    ensure!(
        a.n("trashed", 0) == 0 && !a.b("missing") && !a.b("hashMismatch"),
        "请重新定位素材「{}」",
        i.s("name")
    );
    validate_reference(i, a)
}
/// Editing an existing film is allowed with offline media. It must still
/// reference known immutable versions, even on muted and hidden tracks.
pub fn validate_reference(i: &V, a: &V) -> Result<()> {
    ensure!(
        i["sha"] == a["sha"],
        "引用的素材版本不同，请重新定位「{}」",
        i.s("name")
    );
    ensure!(
        i["kind"] == kind(a) || i["kind"] == "audio" && a.b("audio"),
        "素材和轨道类型不符"
    );
    if matches!(i.s("kind"), "video" | "audio") {
        let offset = i.f("offset", 0.);
        ensure!(
            offset < a.f("duration", 0.) && offset + span(i) <= a.f("duration", 0.) + 8.,
            "选段超过素材时长"
        )
    }
    Ok(())
}
pub fn settings(f: &V, changes: &V) -> Result<V> {
    let len = duration(f);
    let mut s = json!({"width":f["width"],"height":f["height"],"fps":f["fps"],"codec":"h264","bitrate":0,"audioBitrate":192,
  "device":"auto","start":0,"end":len,"name":f["name"]});
    merge(
        &mut s,
        fields(
            changes,
            &[
                "width",
                "height",
                "fps",
                "codec",
                "bitrate",
                "audioBitrate",
                "device",
                "start",
                "end",
                "name",
            ],
        ),
    );
    if changes.b("reuse") && matches!(s.s("codec"), "h264" | "hevc") {
        s["reuse"] = json!(true);
    }
    text(s.s("name"), 124)?;
    let start = s.range("start", 0, 0, len - 1)?;
    s.range("end", len, start + 1, len)?;
    dimensions(&s)?;
    range(&s, "bitrate", 0., 250.)?;
    s.range("audioBitrate", 192, 32, 320)?;
    ensure!(
        matches!(s.s("codec"), "h264" | "hevc" | "aac" | "wav" | "mp3")
            && matches!(s.s("device"), "cpu" | "auto" | "nvenc"),
        "编码器设置无效"
    );
    Ok(s)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn integration() {
        let mut i = item(&uid(), 0, 1000, None);
        merge(&mut i, json!({"speed":0.5,"endSpeed":1.5,"offset":120}));
        assert_eq!(source(&i, 500.), 495.);
        assert!((position(&i, 495.) - 500.).abs() < 0.001);
        i["reverse"] = json!(true);
        assert_eq!(source(&i, 500.), 745.);
        i["freeze"] = json!(true);
        assert_eq!(source(&i, 500.), 120.);
    }
    #[test]
    fn reject_overlap() {
        let mut f = project("测试", 1280, 720, 30.);
        let i = item(f["tracks"][2].s("id"), 0, 1000, None);
        f["items"] = json!([i]);
        validate(&f).unwrap();
        let mut b = i.clone();
        b["id"] = json!(uid());
        f["items"] = json!([i, b]);
        assert!(validate(&f).is_err());
    }
}
