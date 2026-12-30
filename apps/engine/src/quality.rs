//! Advisory render diagnostics. A missing FFmpeg analysis filter may
//! disable hints, but it can never skip strict, full-file decoding.
use crate::{common::*, process::capture, review, studio};

const EVENTS: usize = 300;
const MAX_META: usize = 16 * 1024 * 1024;

/// FFmpeg emits *_start for an interval reaching EOF without a matching
/// *_end. Stream metadata may arrive in blocks, so sort on time.
pub(crate) fn intervals(text: &str, key: &str, duration: i64, min: i64) -> Vec<(i64, i64)> {
    let mut points = vec![];
    for line in text.lines() {
        let Some((tag, value)) = line.strip_prefix(key).and_then(|s| s.split_once('=')) else {
            continue;
        };
        if !matches!(tag, "_start" | "_end") {
            continue;
        }
        if let Some(time) = value.trim().parse::<f64>().ok().filter(|v| v.is_finite()) {
            points.push((
                ((time * 1000.).round() as i64).clamp(0, duration),
                tag == "_start",
            ));
        }
    }
    points.sort_unstable();
    let mut ranges = vec![];
    let mut start = None;
    for (time, begin) in points.into_iter().chain([(duration, false)]) {
        if begin {
            start.get_or_insert(time);
        } else if let Some(t) = start.take() {
            if time - t >= min {
                ranges.push((t, time));
            }
        }
    }
    ranges
}
fn issue(code: &str, start: i64, end: i64, message: &str) -> V {
    json!({"code":code,"start":start,"end":end,"message":message,"level":"warning"})
}
fn subtitles(f: &V, stats: &V, issues: &mut Vec<V>) {
    let mut cues = f
        .arr("items")
        .iter()
        .filter(|i| {
            studio::subtitle(i)
                && f.arr("tracks")
                    .iter()
                    .any(|t| t["id"] == i["track"] && !t.b("hidden"))
        })
        .collect::<Vec<_>>();
    cues.sort_by_key(|i| i.n("start", 0));
    let mut active = Vec::<(&V, [f64; 4])>::new();
    for cue in cues {
        if issues.len() > EVENTS {
            break;
        }
        let start = cue.n("start", 0);
        let end = studio::at_end(cue);
        let mut push = |code, msg| {
            let mut hint = issue(code, start, end, msg);
            hint["clip"] = cue["id"].clone();
            issues.push(hint)
        };
        let bounds: &V = &stats["captionBounds"][cue.s("id")];
        let [l, t, r, b] = serde_json::from_value::<[f64; 4]>(bounds.clone()).unwrap_or_default();
        if r <= l || b <= t {
            push("captionEmpty", "字幕没有可见文字，请检查内容、时长和透明度");
            continue;
        }
        if l < 0. || t < 0. || r > 1. || b > 1. {
            push("captionOutside", "字幕可能超出画面，请检查位置和字号");
        } else if l < 0.05 || t < 0.05 || r > 0.95 || b > 0.95 {
            push("captionMargin", "字幕贴近画面边缘，建议预留 5% 安全边距");
        }
        active.retain(|(i, _)| studio::at_end(i) > start);
        if active
            .iter()
            .any(|(_, rect)| l < rect[2] && t < rect[3] && r > rect[0] && b > rect[1])
        {
            push(
                "captionOverlap",
                "不同轨道的字幕时间和文字范围重叠，请检查排版",
            );
        }
        active.push((cue, [l, t, r, b]));
    }
}
fn requests(p: &V, issues: &mut Vec<V>) {
    for d in p.arr("decisions") {
        if issues.len() > EVENTS {
            break;
        }
        let q = d.s("query");
        let chosen = &d["chosen"];
        if !q.is_empty() && chosen.s("exact").is_empty() && chosen.f("semantic", 0.) < 0.32 {
            let start = d.n("start", 0);
            let mut row = issue(
                "query",
                start,
                studio::at_end(d),
                &format!("未找到「{q}」的命中依据，请确认镜头内容"),
            );
            row["clip"] = d["clip"].clone();
            issues.push(row);
        }
    }
}
fn finalize(mut issues: Vec<V>) -> V {
    let capped = issues.len() > EVENTS;
    issues.truncate(EVENTS);
    issues.sort_by_key(|i| i.n("start", 0));
    for i in &mut issues {
        let key = sha(json!([i["code"], i["clip"], i["start"], i["end"]]).to_string());
        i["id"] = json!(&key[..32]);
    }
    json!({"issues":issues,"truncated":capped,"thresholds":{"blackFraction":0.98,"blackMs":100,
           "freezeDb":-60,"freezeMs":1000,"silenceDb":-50,"silenceMs":800,"margin":0.05}})
}
impl Engine {
    pub fn inspect_render(
        &self,
        p: &V,
        f: &V,
        output: &crate::render::Output,
        c: &Cancel,
    ) -> Result<V> {
        let mut cmd = self.ffmpeg(c)?;
        let audio = output.media.b("audio");
        cmd.args(["-xerror","-err_detect","explode","-protocol_whitelist","file","-i"]).arg(&output.file)
            .args(["-map","0:V:0","-map","0:a:0?","-vf",
              "blackdetect=d=0.1:pic_th=0.98:pix_th=0.10,freezedetect=n=-60dB:d=1,metadata=mode=print:file=-:direct=1"]);
        if audio {
            cmd.args([
                "-af",
                "silencedetect=n=-50dB:d=0.8,ametadata=mode=print:file=-:direct=1",
            ]);
        }
        let duration = studio::duration(f);
        let mut issues = vec![];
        subtitles(f, &output.stats, &mut issues);
        requests(p, &mut issues);
        let meta = capture(cmd.args(["-f", "null", "-"]), &[], c, 14400, MAX_META);
        let measured = meta.is_ok();
        match meta {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                for (tag, ms, code, label) in [
                    ("lavfi.black", 100, "black", "接近全黑的画面"),
                    (
                        "lavfi.freezedetect.freeze",
                        1000,
                        "freeze",
                        "画面持续静止，请确认是否为定格",
                    ),
                    (
                        "lavfi.silence",
                        800,
                        "silence",
                        "音轨接近静音，请检查声音衔接",
                    ),
                ] {
                    for (start, end) in intervals(&text, tag, duration, ms) {
                        if issues.len() > EVENTS {
                            break;
                        }
                        issues.push(issue(code, start, end, label));
                    }
                }
            }
            Err(e) => {
                c.check()?;
                self.decode_check(&output.file, c)?;
                let mut skip = issue(
                    "analysisUnavailable",
                    0,
                    duration,
                    "仅完成严格解码，黑场、冻结和静音检测不可用",
                );
                skip["detail"] = json!(e.to_string().chars().take(200).collect::<String>());
                issues.insert(0, skip);
            }
        }
        if !audio && !p["spec"].b("silent") {
            issues.push(issue(
                "noAudio",
                0,
                duration,
                "未检测到音轨，请确认是否需要声音",
            ));
        }
        let mut report = finalize(issues);
        report["measured"] = json!(measured);
        report["audio"] = json!(audio);
        Ok(report)
    }
}

pub fn mark(p: &mut V, a: &V) -> Result<()> {
    let key = id(a.s("issue"))?;
    let hint = p["preview"]["quality"]
        .arr("issues")
        .iter()
        .find(|v| v["id"] == key && v["level"] == "warning" && v["code"] != "analysisUnavailable")
        .context("该项目不支持标记，或审片版本已更新")?;
    ensure!(p["preview"]["revision"] == p["revision"], "请刷新审片");
    let mark = a["action"] == "expect";
    let mut list = p
        .arr("expectedIssues")
        .iter()
        .filter(|v| **v != key)
        .cloned()
        .collect::<Vec<_>>();
    if mark {
        list.push(json!(key));
    }
    let note = format!(
        "v{} · {:.2} 秒 · {} · {}",
        p.n("revision", 0),
        hint.f("start", 0.) / 1000.,
        if mark { "标为预期" } else { "撤销预期" },
        hint.s("message")
    );
    p["expectedIssues"] = json!(list);
    review::history(p, note);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spans_ending_at_eof() {
        let data="lavfi.black_start=1.6\nlavfi.black_start=0\nlavfi.black_end=0.2\nlavfi.black_start=0.5\nlavfi.black_end=0.533";
        assert_eq!(
            intervals(data, "lavfi.black", 2000, 100),
            vec![(0, 200), (1600, 2000)]
        );
    }
}
