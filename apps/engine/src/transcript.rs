//! Sentence-level edits use absolute source milliseconds. Keep titles and
//! caption corrections out of the source. One plan drives both preview and save.
use crate::{common::*, media::secs, process::capture, quality, studio, task::Lane};
use serde::Serialize;

#[derive(Debug, PartialEq, Serialize)]
struct Take {
    start: i64,
    end: i64,
    at: i64,
}
type Span = (i64, i64);

fn ranges(a: &V, key: &str, duration: i64) -> Result<Vec<Span>> {
    ensure!(
        a[key].is_array() && a.arr(key).len() < 10000,
        "请提供少于 10000 段的时间列表"
    );
    let mut last = 0;
    let mut list = vec![];
    for (n, v) in a.arr(key).iter().enumerate() {
        let start = v.range("start", -1, 0, duration - 1)?;
        let end = v.range("end", -1, start + 1, duration)?;
        ensure!(
            start >= last,
            "第 {} 段与上一段重叠或顺序错误，请先合并或调整时间",
            n + 1
        );
        if key == "cues" {
            let t = v.field("text")?.trim();
            ensure!(
                !t.is_empty() && t.chars().count() <= 6000,
                "第 {} 句字幕为空或过长",
                n + 1
            );
        }
        last = end;
        list.push((start, end));
    }
    Ok(list)
}

// Remove only the interior of a chosen pause. Even a detector that calls
// soft speech silence cannot cut a caption or its protected margins.
fn cuts(pauses: &[Span], cues: &[Span], lead: i64, tail: i64, duration: i64) -> Vec<Span> {
    let mut out = vec![];
    let mut k = 0;
    for &(start, end) in pauses {
        let mut x = if start == 0 { 0 } else { start + tail };
        let y = if end == duration {
            duration
        } else {
            end - lead
        };
        while k < cues.len() && cues[k].1 + tail <= x {
            k += 1
        }
        for &(l, r) in &cues[k..] {
            if l - lead >= y {
                break;
            }
            if x < l - lead {
                out.push((x, l - lead))
            }
            x = x.max(r + tail);
            if x >= y {
                break;
            }
        }
        if x < y {
            out.push((x, y))
        }
    }
    out
}

fn plan(a: &V, duration: i64) -> Result<Vec<Take>> {
    let cues = ranges(a, "cues", duration)?;
    let pauses = ranges(a, "pauses", duration)?;
    let lead = a.range("lead", 120, 0, 3000)?;
    let tail = a.range("tail", 180, 0, 3000)?;
    let remove = cuts(&pauses, &cues, lead, tail, duration);
    let mut order = vec![];
    let mut selected = vec![false; cues.len()];
    ensure!(a["order"].is_array(), "请提供选句顺序");
    for i in a.arr("order") {
        let n = i.as_u64().context("选句编号无效")? as usize;
        ensure!(n < cues.len() && !selected[n], "选句不存在或重复");
        selected[n] = true;
        order.push(n);
    }
    let mut spans = vec![];
    if cues.is_empty() {
        ensure!(!remove.is_empty(), "请先导入字幕或勾选可移除的停顿");
        spans.push((0, duration));
    } else {
        ensure!(!order.is_empty(), "请至少保留一句");
        // Consecutive source sentences stay a single take. A shared gap at
        // a reorder boundary must never cause repeated sound.
        let boundary = |i: usize| {
            let left = cues[i - 1].1;
            let right = cues[i].0;
            left + (right - left) * tail / (lead + tail).max(1)
        };
        let mut n = 0;
        while n < order.len() {
            let i = order[n];
            while n + 1 < order.len() && order[n + 1] == order[n] + 1 {
                n += 1
            }
            let j = order[n];
            let start = if i == 0 && !a.b("trimEnds") {
                0
            } else {
                (cues[i].0 - lead).max(if i == 0 {
                    0
                } else if selected[i - 1] {
                    boundary(i)
                } else {
                    cues[i - 1].1
                })
            };
            let end = if j + 1 == cues.len() && !a.b("trimEnds") {
                duration
            } else {
                (cues[j].1 + tail).min(if j + 1 == cues.len() {
                    duration
                } else if selected[j + 1] {
                    boundary(j + 1)
                } else {
                    cues[j + 1].0
                })
            };
            spans.push((start, end));
            n += 1;
        }
    }
    let mut takes = vec![];
    let mut at = 0;
    for (mut x, y) in spans {
        let p = remove.partition_point(|&(_, r)| r <= x);
        for &(l, r) in &remove[p..] {
            if l >= y {
                break;
            }
            if l > x {
                takes.push(Take {
                    start: x,
                    end: l,
                    at,
                });
                at += l - x;
            }
            x = x.max(r);
        }
        if x < y {
            takes.push(Take {
                start: x,
                end: y,
                at,
            });
            at += y - x
        }
    }
    ensure!(!takes.is_empty(), "选中的停顿会移除整段，请撤销部分勾选");
    ensure!(
        at <= duration && takes.len() + order.len() <= 10000,
        "片段过多，请减少切点或分段处理"
    );
    Ok(takes)
}
fn populate(f: &mut V, asset: &V, cues: &[V], takes: &[Take]) {
    let lane = if studio::kind(asset) == "audio" { 3 } else { 0 };
    let media = f["tracks"][lane].s("id");
    let text = f["tracks"][2].s("id");
    let mut items = Vec::with_capacity(takes.len() + cues.len());
    for &Take { start, end, at } in takes {
        let mut clip = studio::item(media, at, end - start, Some(asset));
        clip["offset"] = json!(start);
        items.push(clip);
        let p = cues.partition_point(|v| v.n("start", 0) < start);
        for v in &cues[p..] {
            if v.n("start", 0) >= end {
                break;
            }
            items.push(studio::subtitle_item(
                text,
                at + v.n("start", 0) - start,
                at + v.n("end", 0) - start,
                v.s("text").trim(),
            ));
        }
    }
    f["items"] = json!(items);
}
impl Engine {
    fn speech_source(&self, a: &V) -> Result<V> {
        let asset = self.asset(a.field("id")?)?;
        ensure!(
            asset["sha"] == a.field("sha")?,
            "原片版本已变更，请重新打开"
        );
        ensure!(
            studio::kind(&asset) != "image" && (1..=86400000).contains(&asset.n("duration", 0)),
            "请使用不超过 24 小时的视频或音频"
        );
        self.live(&asset)?;
        Ok(asset)
    }
    pub(crate) fn silence_scan(&self, a: &V, c: &Cancel) -> Result<V> {
        let asset = self.speech_source(a)?;
        ensure!(asset.b("audio"), "原片没有音轨");
        let db = a.range("db", -36, -80, -10)?;
        let min = a.range("min", 600, 100, 60000)?;
        let _slot = self.jobs.enter(Lane::Analyze, c)?;
        let file = self.live(&asset)?;
        let filter = format!(
            "silencedetect=n={db}dB:d={},ametadata=mode=print:file=-:direct=1",
            secs(min)
        );
        let raw = capture(
            self.ffmpeg(c)?
                .args(["-xerror", "-protocol_whitelist", "file", "-i"])
                .arg(file)
                .args(["-map", "0:a:0", "-af", &filter, "-f", "null", "-"]),
            &[],
            c,
            14400,
            16 * 1024 * 1024,
        )?;
        self.live(&asset)?;
        let spans = quality::intervals(
            &String::from_utf8_lossy(&raw),
            "lavfi.silence",
            asset.n("duration", 0),
            min,
        );
        ensure!(spans.len() < 10000, "停顿数量超限，请提高最短时长");
        Ok(V::Array(
            spans
                .iter()
                .map(|(start, end)| json!({"start":start,"end":end}))
                .collect(),
        ))
    }
    pub fn transcript(&self, a: &V) -> Result<V> {
        let op = a.field("op")?;
        if op == "cancel" {
            let stop = json!({"window":a["window"],"stop":true});
            self.monitor("silence", &stop)?;
            return self.monitor("listen", &stop);
        }
        ensure!(!self.jobs.maintenance(), "正在维护工作区");
        if op == "scan" {
            return self.monitor("silence", a);
        }
        if op == "original" {
            let f = self.film(a.s("id"))?;
            if f["revision"] != 2 || !valid_id(f.s("transcriptBase")) {
                return Ok(V::Null);
            }
            let base = self.one(
                "SELECT data FROM film_versions WHERE film=? AND revision=1 AND visible=1",
                [f.s("id")],
            )?;
            return Ok(if base["transcriptOrigin"] == f["transcriptBase"] {
                base
            } else {
                V::Null
            });
        }
        ensure!(
            matches!(op, "plan" | "audition" | "create"),
            "未知文字剪辑操作"
        );
        let asset = self.speech_source(a)?;
        let duration = asset.n("duration", 0);
        let takes = plan(a, duration)?;
        let length = takes.last().map_or(0, |t| t.at + t.end - t.start);
        if op == "plan" {
            return Ok(json!({"ranges":takes,"duration":length,"removed":duration-length}));
        }
        let (w, h) = if studio::kind(&asset) == "audio" {
            (1280., 720.)
        } else {
            (asset.f("width", 0.), asset.f("height", 0.))
        };
        let scale = (1920. / w.max(h)).min(1.);
        let edge = |v: f64| ((v * scale / 2.).round() as i64 * 2).max(64);
        let fps = asset.f("fps", 0.);
        let title = asset
            .s("title")
            .chars()
            .filter(|ch| !ch.is_control())
            .take(65)
            .collect::<String>();
        let name = format!("文字粗剪 · {}", title.trim());
        let mut original = studio::project(
            text(a.name("name", name.trim()), 80)?,
            edge(w),
            edge(h),
            if (1.0..=120.).contains(&fps) {
                fps
            } else {
                30.
            },
        );
        let mut film = original.clone();
        populate(&mut film, &asset, a.arr("cues"), &takes);
        if op == "audition" {
            let at = a.range("at", 0, 0, length)?.saturating_sub(1400).max(0);
            return self.monitor(
                "listen",
                &json!({"window":a["window"],"at":at,"length":4000,"resolution":640,"film":film}),
            );
        }
        populate(
            &mut original,
            &asset,
            a.arr("cues"),
            &[Take {
                start: 0,
                end: duration,
                at: 0,
            }],
        );
        let key = uid();
        original["transcriptOrigin"] = json!(key);
        film["transcriptBase"] = json!(key);
        self.commit_transcript(&film, original)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn speech_margins_and_order() -> Result<()> {
        let mut a = json!({"cues":[{"start":100,"end":300,"text":"甲"},{"start":350,"end":410,"text":"乙"},{"start":610,"end":780,"text":"丙"}],"lead":100,"tail":100,"order":[2,0],"pauses":[]});
        assert_eq!(
            plan(&a, 1000)?,
            vec![
                Take {
                    start: 510,
                    end: 1000,
                    at: 0
                },
                Take {
                    start: 0,
                    end: 350,
                    at: 490
                }
            ]
        );
        a["order"] = json!([1, 0, 2]);
        assert_eq!(
            plan(&a, 1000)?.iter().map(|t| t.end - t.start).sum::<i64>(),
            1000
        );
        a["order"] = json!([0, 1, 2]);
        a["pauses"] = json!([{"start":0,"end":1000}]);
        a["lead"] = json!(40);
        a["tail"] = json!(60);
        assert_eq!(
            plan(&a, 1000)?,
            vec![
                Take {
                    start: 60,
                    end: 470,
                    at: 0
                },
                Take {
                    start: 570,
                    end: 840,
                    at: 410
                }
            ]
        );
        Ok(())
    }
}
