//! Checks use the rendered film and its revision. Timeline order by itself
//! cannot prove a source contributed a pixel to the picture.
use crate::{common::*, planning};
use std::collections::HashMap;

pub fn visibility(p: &V, f: &V, stats: &V) -> Result<V> {
    let observed = stats["firstVisibleFrames"]
        .as_object()
        .context("渲染器未返回可见帧检查结果")?;
    let frames = stats["frames"].as_u64().context("缺少合成帧数")?;
    let mut sources: HashMap<&str, u64> = HashMap::new();
    let mut visible = vec![];
    for item in f
        .arr("items")
        .iter()
        .filter(|i| matches!(i.s("kind"), "video" | "image"))
    {
        if let Some(frame) = observed.get(item.s("id")).and_then(V::as_u64) {
            ensure!(frame < frames, "可见帧编号超出范围");
            let key = item.field("asset")?;
            sources
                .entry(key)
                .and_modify(|t| *t = (*t).min(frame))
                .or_insert_with(|| {
                    visible.push(key);
                    frame
                });
        }
    }
    let earliest = sources.values().copied().min();
    let mut issues = vec![];
    let required = planning::required(p)?;
    for key in &required {
        if !sources.contains_key(key.as_str()) {
            let item = f
                .arr("items")
                .iter()
                .find(|i| i["asset"] == *key && matches!(i.s("kind"), "video" | "image"))
                .unwrap_or(&V::Null);
            issues.push(json!({"code":"requiredHidden","level":"error","clip":item["id"],"start":item.n("start",0),"asset":key,
                "message":format!("必用素材「{}」在合成画面中不可见，请检查轨道遮挡、位置、透明度或蒙版",item.name("name","原片"))}));
        }
    }
    let first = p["spec"].s("firstAsset");
    if let (Some(&actual), Some(expected)) = (sources.get(first), earliest) {
        if actual > expected {
            let ms = |n: u64| (n as f64 * 1000. / f.f("fps", 30.)).round() as i64;
            issues.push(json!({"code":"lateOpening","level":"error","asset":first,"start":ms(expected),"end":ms(actual),
                "message":format!("指定开头在首个原片画面不可见。其他原片从第 {expected} 帧出镜，指定原片到第 {actual} 帧才出现，请调整遮挡或顺序。")}));
        }
    }
    Ok(
        json!({"requiredIds":required,"visibleAssets":visible,"firstPictureFrame":earliest,"frameIndexBase":0,
        "firstByAsset":sources,"issues":issues}),
    )
}

// Derive fields missing from pre-1.3 reviews from the exact approved
// revision. Never rewrite historical movies or claim a scan we did not run.
pub fn legacy(p: &mut V, f: &V) {
    if !p["preview"]["id"].is_string()
        || p["preview"]["visibility"].is_object()
        || p["preview"]["revision"] != f["revision"]
        || p["revision"] != f["revision"]
    {
        return;
    }
    if let Ok(value) = visibility(p, f, &p["preview"]["stats"]) {
        p["preview"]["visibility"] = value;
    }
    let items = f
        .arr("items")
        .iter()
        .map(|i| (i.s("id"), i))
        .collect::<HashMap<_, _>>();
    if let Some(rows) = p["decisions"].as_array_mut() {
        for row in rows {
            if let Some(item) = items.get(row.s("clip")) {
                row["sourceOut"] = json!(item.f("offset", 0.) + crate::studio::span(item));
                merge(
                    row,
                    fields(item, &["freeze", "reverse", "speed", "endSpeed"]),
                );
            }
        }
    }
    captions(p, f);
}

pub fn enforce(check: &V) -> Result<()> {
    if let Some(issue) = check.arr("issues").iter().find(|v| v["level"] == "error") {
        bail!("{}", issue.s("message"));
    }
    Ok(())
}

pub fn history(p: &mut V, note: String) {
    let mut rows = p.arr("changes").to_vec();
    rows.push(json!(note));
    let skip = rows.len().saturating_sub(30);
    p["changes"] = json!(&rows[skip..]);
}

/// Rebuild the live checklist from the saved timeline. A checked cue is
/// valid for this revision only. A new transcription has new cue IDs.
pub fn captions(p: &mut V, f: &V) {
    use crate::studio::{at_end, subtitle};
    let checked = if p["checkedRevision"] == f["revision"] {
        p.arr("checkedCaptions").to_vec()
    } else {
        vec![]
    };
    let mut cues = f
        .arr("items")
        .iter()
        .filter(|i| {
            subtitle(i)
                && !i.s("text").trim().is_empty()
                && !f
                    .arr("tracks")
                    .iter()
                    .any(|t| t["id"] == i["track"] && t.b("hidden"))
        })
        .collect::<Vec<_>>();
    cues.sort_by_key(|i| i.n("start", 0));
    let mut pending = vec![];
    let mut list = vec![];
    if let Some(rows) = p["decisions"].as_array_mut() {
        for d in rows {
            let mut ids = vec![];
            if d.b("watchCaptions") || !d.arr("captionReview").is_empty() {
                d["watchCaptions"] = json!(true);
                for cue in &cues {
                    if cue.n("start", 0) >= at_end(d) {
                        break;
                    }
                    if at_end(cue) <= d.n("start", 0) {
                        continue;
                    }
                    let done = checked.contains(&cue["id"]);
                    if !done {
                        ids.push(&cue["id"]);
                        if !pending.contains(&&cue["id"]) {
                            pending.push(&cue["id"]);
                        }
                    }
                    if !list.iter().any(|row: &V| row["id"] == cue["id"]) {
                        list.push(json!({"id":cue["id"],"clip":d["clip"],"start":cue["start"],"end":at_end(cue),
                            "text":cue.s("text").chars().take(160).collect::<String>(),"checked":done}));
                    }
                }
            }
            d["captionReview"] = json!(ids);
        }
    }
    p["captionReview"] = json!(pending);
    p["captionChecks"] = json!(list);
    p["checkedRevision"] = f["revision"].clone();
    p["checkedCaptions"] = json!(checked);
    if let Some(notes) = p["notes"].as_array_mut() {
        notes.retain(|n| {
            !n.as_str()
                .is_some_and(|s| s.ends_with("秒的画面已替换，请复核该段字幕"))
        });
    }
}
pub fn check_caption(p: &mut V, f: &V, a: &V) -> Result<()> {
    let key = id(a.s("caption"))?;
    captions(p, f);
    let row = p
        .arr("captionChecks")
        .iter()
        .find(|r| r["id"] == key && r["clip"] == a["clip"])
        .context("字幕或画面已变化，请重新审片")?;
    let time = row.f("start", 0.) / 1000.;
    let checked = a.s("action") == "check_caption";
    let mut marks = p
        .arr("checkedCaptions")
        .iter()
        .filter(|k| **k != key)
        .cloned()
        .collect::<Vec<_>>();
    if checked {
        marks.push(json!(key));
    }
    p["checkedCaptions"] = json!(marks);
    captions(p, f);
    history(
        p,
        format!(
            "v{} · {time:.2} 秒 · 字幕{}",
            f.n("revision", 0),
            if checked {
                "已核对"
            } else {
                "恢复待核对"
            }
        ),
    );
    Ok(())
}

/// Keep film names out of the stored ranking and Agent response. A manual
/// exception must refer to the same set of other projects at commit time.
pub fn references(cards: &V, film: &str, asset: &str) -> V {
    let mut used = cards
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["id"] != film && row.arr("sources").iter().any(|id| id == asset))
        .map(|r| (r.s("id"), r.s("name")))
        .collect::<Vec<_>>();
    if used.is_empty() {
        return V::Null;
    }
    used.sort_unstable();
    json!({"usedIn":used.iter().take(5).map(|v|v.1).collect::<Vec<_>>(),"useCount":used.len(),
           "reuseKey":sha(json!([film,asset,used]).to_string())})
}

pub fn cuts(p: &V) -> Vec<V> {
    p.arr("decisions")
        .iter()
        .map(|d| {
            let mut row = fields(
                d,
                &[
                    "clip",
                    "query",
                    "offset",
                    "sourceOut",
                    "start",
                    "length",
                    "reverse",
                    "freeze",
                    "speed",
                    "endSpeed",
                ],
            );
            merge(&mut row, fields(&d["chosen"], &["asset", "title", "label"]));
            row["shot"] = d["chosen"]["id"].clone();
            row
        })
        .collect()
}

fn differences(before: &[V], after: &[V]) -> Vec<V> {
    let mut prior = before
        .iter()
        .map(|row| (row.s("clip"), row))
        .collect::<HashMap<_, _>>();
    let mut changes = vec![];
    for to in after {
        if let Some(from) = prior.remove(to.s("clip")) {
            if from != to {
                changes.push(json!({"kind":"changed","before":from,"after":to}));
            }
        } else {
            changes.push(json!({"kind":"added","after":to}));
        }
    }
    for from in before {
        if prior.contains_key(from.s("clip")) {
            changes.push(json!({"kind":"removed","before":from}));
        }
    }
    changes.sort_by_key(|d| d["after"].n("start", d["before"].n("start", 0)));
    changes
}
impl Engine {
    pub fn compare_review(&self, a: &V) -> Result<V> {
        let p = self.production(a.s("id"))?;
        let current = p.n("revision", 0);
        ensure!(
            current > 0 && current == a.n("revision", 0),
            "工程版本已变化，请刷新审片"
        );
        let versions=self.list("SELECT json_object('revision',revision,'id',id) FROM production_artifacts
            WHERE production=? AND revision<? AND kind='preview' AND ready=1 ORDER BY revision DESC LIMIT 40",
            params![p.s("id"),current])?;
        let Some(v) = versions.first() else {
            return Ok(json!({"versions":[]}));
        };
        let rev = a.n("compare", v.n("revision", 0));
        ensure!(
            versions.iter().any(|row| row["revision"] == rev),
            "请选择该任务已有的审片版本"
        );
        let record=self.one("SELECT data FROM production_artifacts WHERE production=? AND kind='preview' AND revision=? AND ready=1",
           params![p.s("id"),rev])?;
        let prev = &record["artifact"];
        let available = self.file(prev.s("id"), "file", None).is_ok();
        let changes = record["cuts"]
            .as_array()
            .map(|old| differences(old, &cuts(&p)));
        Ok(
            json!({"versions":versions,"id":prev["id"],"revision":rev,"available":available,"duration":prev["media"]["duration"],
            "changes":changes,"first":record.arr("cuts").len()}),
        )
    }
}

pub fn feedback(p: &mut V, n: usize, a: &V) -> Result<()> {
    let d = &mut p["decisions"][n];
    let label = match a.s("vote") {
        "keep" => "接受",
        "reject" => {
            ensure!(!d.b("locked"), "请先解锁镜头");
            "待替换"
        }
        "clear" => "撤销评价",
        _ => bail!("请选择接受、待替换或撤销评价"),
    };
    d["feedback"] = if a.s("vote") == "clear" {
        V::Null
    } else {
        a["vote"].clone()
    };
    let title = d["chosen"].s("title").to_owned();
    history(
        p,
        format!(
            "v{} · 第 {} 段 · {label}「{title}」",
            p.n("revision", 0),
            n + 1
        ),
    );
    Ok(())
}
