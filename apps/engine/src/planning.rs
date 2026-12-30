use crate::{
    analysis::{self, similar},
    common::*,
    review, studio,
    task::Lane,
    workflow::{clear, ok},
};
use std::collections::{HashMap, HashSet};

pub fn digest(f: &V) -> Result<String> {
    let mut v = f.clone();
    v["updated"] = json!(0);
    v["revision"] = json!(0);
    Ok(sha(serde_json::to_vec(&v)?))
}
fn size(hit: &V) -> i64 {
    hit.n("end", 0) - hit.n("start", 0)
}
fn choice(h: &V) -> V {
    fields(
        h,
        &[
            "id", "asset", "title", "start", "end", "label", "score", "quality", "semantic",
            "exact", "evidence",
        ],
    )
}
fn available(h: &V, used: &[Option<V>], skip: usize) -> bool {
    !h.s("hash").is_empty()
        && used.iter().enumerate().all(|(index, v)| {
            index == skip
                || v.as_ref()
                    .is_none_or(|u| !similar(u.s("hash"), h.s("hash")))
        })
}
fn media(f: &V) -> Vec<&V> {
    let mut items = f
        .arr("items")
        .iter()
        .filter(|i| matches!(i.s("kind"), "video" | "image"))
        .collect::<Vec<_>>();
    items.sort_by_key(|i| i.n("start", 0));
    items
}
pub(crate) fn required(p: &V) -> Result<Vec<String>> {
    let spec = &p["spec"];
    let mut need = spec
        .arr("requiredIds")
        .iter()
        .filter_map(V::as_str)
        .map(str::to_string)
        .collect::<Vec<_>>();
    for link in spec.arr("requiredLinks") {
        let row = p
            .arr("sources")
            .iter()
            .find(|s| s["link"] == *link && ok(&s["analysis"]))
            .context("必用的指定作品未能分析，未替换为其他素材")?;
        let k = row.field("asset")?.to_owned();
        if !need.contains(&k) {
            need.push(k)
        }
    }
    Ok(need)
}
pub fn coverage(p: &V, f: &V) -> Result<()> {
    let items = media(f);
    let visible = |i: &&V| {
        f.arr("tracks")
            .iter()
            .any(|t| t["id"] == i["track"] && !t.b("hidden"))
            && (if i.arr("keys").is_empty() {
                i.f("opacity", 100.) > 0.
            } else {
                i.arr("keys").iter().any(|k| k.f("opacity", 0.) > 0.)
            })
    };
    for k in required(p)? {
        ensure!(
            items.iter().filter(|i| visible(i)).any(|i| i["asset"] == k),
            "必用原片不在当前可见时间线上，请核对工程"
        );
    }
    if let Some(first) = p["spec"]["firstAsset"].as_str() {
        ensure!(
            items.iter().any(|i| visible(i) && i["asset"] == first),
            "开头必须使用指定原片"
        );
    }
    Ok(())
}
pub struct Selection {
    picks: Vec<(String, V, Vec<V>, String)>,
    available: i64,
}
pub fn choose(e: &Engine, p: &mut V, c: &Cancel) -> Result<Selection> {
    let spec = &p["spec"];
    let mut queries = spec
        .arr("queries")
        .iter()
        .filter_map(V::as_str)
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if queries.is_empty() {
        queries.push(String::new());
    }
    let ids = p
        .arr("sources")
        .iter()
        .filter(|s| ok(&s["analysis"]))
        .filter_map(|s| s["asset"].as_str())
        .collect::<Vec<_>>();
    let (w, h) = analysis::format_size(spec.s("ratio"))?;
    let opt = json!({"ids":ids,"explain":true,"max":500,"minQuality":spec["minQuality"],"clean":true,"unique":false,
  "exclude":spec["exclude"],"avoidUsed":spec["avoidUsed"],"targetRatio":w as f64/h as f64});
    let _slot = e.jobs.enter(Lane::Analyze, c)?;
    let mut groups = e.find(&queries, &opt, c)?;
    for group in &mut groups {
        group.retain(|h| h["id"].is_string() && !h.s("hash").is_empty());
    }
    let count = spec.n("count", 0) as usize;
    let target = (spec.f("seconds", 0.) * 1000.).round() as i64;
    let ideal = target as f64 / count as f64;
    let group = |n: usize| n * queries.len() / count;
    let required = required(p)?;
    let first = spec.s("firstAsset");
    for k in &required {
        ensure!(
            ids.contains(&k.as_str()),
            "缺少必用原片，未自动替换。请检查分析失败记录"
        );
        // Global top-k truncation must not erase a mandatory edge.
        let missing = groups
            .iter()
            .enumerate()
            .filter(|(_, g)| g.len() >= 500 && !g.iter().any(|h| h["asset"] == *k))
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            let mut scoped = opt.clone();
            scoped["ids"] = json!([k]);
            scoped["max"] = json!(32);
            let terms = missing
                .iter()
                .map(|i| queries[*i].clone())
                .collect::<Vec<_>>();
            for (index, extra) in missing.into_iter().zip(e.find(&terms, &scoped, c)?) {
                groups[index].extend(extra.into_iter().filter(|h| !h.s("hash").is_empty()));
            }
        }
    }
    let mut opening = vec![];
    if !first.is_empty() && !groups[0].iter().any(|h| h["asset"] == first) {
        let mut scoped = opt.clone();
        scoped["ids"] = json!([first]);
        opening = e.find(&[String::new()], &scoped, c)?.remove(0);
        opening.retain(|h| !h.s("hash").is_empty());
        ensure!(
            !opening.is_empty(),
            "指定开头没有可用镜头，请检查去重、已用素材和质量筛选"
        );
    }
    for pool in groups.iter_mut().chain(std::iter::once(&mut opening)) {
        match spec.s("preference") {
            "quality" => pool.sort_by(|a, b| b.f("quality", 0.).total_cmp(&a.f("quality", 0.))),
            "long" => pool.sort_by_key(|h| std::cmp::Reverse(size(h))),
            _ => {}
        }
    }
    let slots = crate::assignment::select(&groups, &required, first, &opening, count, target, c)?;
    let sum = slots.iter().flatten().map(size).sum::<i64>();
    let mut gaps = vec![];
    let mut assigned = HashSet::new();
    let mut picks = vec![];
    for (n, h) in slots.iter().enumerate() {
        let q = &queries[group(n)];
        let Some(hit) = h else {
            gaps.push(q.clone());
            continue;
        };
        let key = hit.s("asset");
        let reason = if n == 0 && !opening.is_empty() && !q.is_empty() {
            "用户指定开头 · 首段关键词未命中"
        } else if n == 0 && key == first {
            "用户指定开头"
        } else if required.iter().any(|k| k == key) && assigned.insert(key) {
            "必用原片"
        } else {
            match hit.s("exact") {
                "tag" => "画面标签匹配",
                "caption" => "台词匹配",
                "asset" => "素材信息匹配",
                _ if !q.is_empty() => "图文语义匹配",
                _ => "画质、时长和方向匹配",
            }
        };
        let pool = &groups[group(n)];
        if sum < target && (size(hit) as f64) < ideal && !gaps.contains(q) {
            gaps.push(q.clone());
        }
        let options = pool
            .iter()
            .filter(|h| available(h, &slots, usize::MAX))
            .take(100)
            .cloned()
            .collect();
        picks.push((q.clone(), hit.clone(), options, reason.to_owned()));
    }
    let missing = gaps
        .iter()
        .map(|q| {
            if q.is_empty() {
                "独立镜头"
            } else {
                q.as_str()
            }
        })
        .collect::<Vec<_>>();
    p["gaps"] = json!(missing);
    p["shortfallMs"] = json!((target - sum).max(0));
    p["slotShortfall"] = json!(count - picks.len());
    Ok(Selection {
        picks,
        available: sum,
    })
}
pub fn compose(e: &Engine, p: &mut V, selected: &Selection, c: &Cancel) -> Result<V> {
    let spec = &p["spec"];
    let picks = &selected.picks;
    ensure!(
        !picks.is_empty(),
        "没有匹配的清晰镜头，请补充素材或检查失败记录"
    );
    let missing = spec
        .arr("queries")
        .iter()
        .filter_map(V::as_str)
        .filter(|q| !picks.iter().any(|(s, _, _, _)| s == q))
        .collect::<Vec<_>>();
    ensure!(
        missing.is_empty(),
        "分镜缺少可用素材 · {}",
        missing.join(" / ")
    );
    let count = spec.n("count", 0) as usize;
    ensure!(
        spec.b("allowShort")
            || picks.len() == count
                && selected.available >= (spec.f("seconds", 0.) * 1000.).round() as i64,
        "独立镜头 {} / {count}，可用 {:.1} 秒。请补充素材或接受短版",
        picks.len(),
        selected.available as f64 / 1000.
    );
    let mut input = spec.clone();
    input["chosen"] = json!(picks
        .iter()
        .map(|(_, h, _, _)| fields(h, &["asset", "start", "end"]))
        .collect::<Vec<_>>());
    let mut plan = e.rough_plan(&input, c)?;
    let f = plan["film"].take();
    coverage(p, &f)?;
    let items = media(&f);
    ensure!(items.len() == picks.len(), "编排选段数量不符");
    let mut decisions = vec![];
    for (i, (query, hit, pool, reason)) in items.iter().zip(picks) {
        let len = i.n("length", 0);
        let mut alternatives = vec![];
        let mut rejects = vec![];
        for h in pool {
            if size(h) < len {
                if rejects.len() < 4 {
                    rejects.push(json!({"shot":h["id"],"reason":"可用区间太短"}))
                }
                continue;
            }
            if alternatives.iter().any(|v: &V| v["id"] == h["id"]) {
                continue;
            }
            alternatives.push(choice(h));
            if alternatives.len() == 4 {
                break;
            }
        }
        let mut decision = json!({"clip":i["id"],"start":i["start"],"offset":i["offset"],"length":len,"locked":false,
   "query":query,"chosen":choice(hit),"alternatives":alternatives,"reason":reason,"rejected":rejects});
        if !p.s("session").is_empty() {
            decision["agentSelection"] = json!(true);
        }
        decisions.push(decision);
    }
    let mut notes = plan["notes"].take();
    if let Some((query, _, _, _)) = picks.first().filter(|v| v.3.contains("关键词未命中")) {
        notes.as_array_mut().unwrap().push(json!(format!(
            "首段关键词未命中「{query}」，已保留指定开头。请确认画面或调整分镜。"
        )));
    }
    if spec.b("captions") && !f.arr("items").iter().any(studio::subtitle) {
        notes
            .as_array_mut()
            .unwrap()
            .push(json!("没有识别出可用台词，请复核字幕"));
    }
    p["decisions"] = json!(decisions);
    p["notes"] = notes;
    p["duration"] = plan["actual"].clone();
    Ok(f)
}
impl Engine {
    pub fn reviewed(&self, p: &V, revision: i64) -> Result<V> {
        let f = self.film(p.field("film")?)?;
        ensure!(
            revision > 0
                && p["revision"] == revision
                && f["revision"] == revision
                && digest(&f)? == p.s("digest"),
            "工程版本已变化，请刷新审片后再操作"
        );
        coverage(p, &f)?;
        Ok(f)
    }
    pub fn sync_film(&self, p: &mut V, f: &V) -> Result<()> {
        coverage(p, f)?;
        let known = p
            .arr("decisions")
            .iter()
            .map(|d| (d.s("clip"), d))
            .collect::<HashMap<_, _>>();
        let mut choices = vec![];
        for i in media(f) {
            let mut row = known
                .get(i.s("id"))
                .map(|s| (*s).clone())
                .unwrap_or_else(|| json!({"query":"","alternatives":[],"locked":false}));
            let offset = i.f("offset", 0.);
            let end = offset + studio::span(i);
            let keep = row["chosen"]["asset"] == i["asset"]
                && row["chosen"].f("start", 0.) <= offset
                && row["chosen"].f("end", 0.) >= end;
            if !keep
                || row["offset"] != i["offset"]
                || row["length"] != i["length"]
                || row["start"] != i["start"]
                || (row.get("sourceOut").is_some()
                    && (row.f("sourceOut", 0.) != end
                        || row.b("reverse") != i.b("reverse")
                        || row.b("freeze") != i.b("freeze")
                        || row.f("speed", 1.) != i.f("speed", 1.)
                        || row.f("endSpeed", 1.) != i.f("endSpeed", 1.)))
            {
                row["watchCaptions"] = json!(true);
                clear(&mut row, &["feedback", "agentSelection"]);
            }
            if !keep {
                clear(&mut row, &["replaced"]);
                if row["chosen"]["asset"] != i["asset"] {
                    clear(&mut row, &["reused"]);
                }
                let a = self.asset(i.s("asset"))?;
                let data = self.insight(i.s("asset")).unwrap_or_default();
                let shot = data
                    .arr("shots")
                    .iter()
                    .find(|s| s.f("start", 0.) <= offset && s.f("end", 0.) >= end)
                    .unwrap_or(&V::Null);
                row["chosen"] = json!({"id":shot.s("id"),"asset":a["id"],"title":a["title"],"start":shot.f("start",offset),"end":shot.f("end",end),
     "score":0,"label":shot.name("label",i.s("name")),"quality":shot["quality"]});
                row["reason"] = json!("手工调整");
            }
            if let Some(pool) = row["alternatives"].as_array_mut() {
                pool.retain(|h| (size(h) as f64) >= studio::span(i));
            }
            merge(
                &mut row,
                json!({"clip":i["id"],"start":i["start"],"length":i["length"],"offset":i["offset"],
                "sourceOut":end,"reverse":i.b("reverse"),"freeze":i.b("freeze"),"speed":i["speed"],"endSpeed":i["endSpeed"]}),
            );
            choices.push(row);
        }
        merge(
            p,
            json!({"film":f["id"],"revision":f["revision"],"duration":studio::duration(f),"digest":digest(f)?,"decisions":choices}),
        );
        if p["preview"]["revision"] != f["revision"] {
            clear(p, &["expectedIssues"]);
        }
        review::captions(p, f);
        if p["preview"]["revision"] != f["revision"] {
            clear(p, &["preview", "approval", "approved"]);
        }
        Ok(())
    }
    /// Rank only newly authorized assets. Never recompute the selected shots.
    pub fn extend_alternatives(&self, p: &mut V, f: &V, added: &[V], c: &Cancel) -> Result<String> {
        let spec = &p["spec"];
        let ids = p
            .arr("sources")
            .iter()
            .filter(|s| added.contains(&s["asset"]) && ok(&s["analysis"]))
            .map(|s| s["asset"].clone())
            .collect::<Vec<_>>();
        let missing = added.len() - ids.len();
        if ids.is_empty() {
            return Ok(format!(
                "新增的 {missing} 条素材未能分析，保留了原审片。请检查素材状态。"
            ));
        }
        let (w, h) = analysis::format_size(spec.s("ratio"))?;
        let opt = json!({"ids":ids,"explain":true,"max":1000,"minQuality":spec["minQuality"],"clean":true,"unique":true,
    "exclude":spec["exclude"],"targetRatio":w as f64/h as f64});
        let _permit = self.jobs.enter(Lane::Analyze, c)?;
        let hits = self.find(&[String::new()], &opt, c)?.remove(0);
        let mut by_term = HashMap::new();
        let terms = spec
            .arr("queries")
            .iter()
            .filter_map(V::as_str)
            .map(str::to_owned)
            .collect::<Vec<_>>();
        if !terms.is_empty() {
            let matching = self.find(&terms, &opt, c)?;
            by_term.extend(terms.into_iter().zip(matching));
        }
        let refs = if spec.b("avoidUsed") {
            Some(self.film_cards()?)
        } else {
            None
        };
        let first = spec.s("firstAsset").to_owned();
        let must = required(p)?;
        let mut count = 0;
        for d in p["decisions"].as_array_mut().context("镜头清单无效")? {
            c.check()?;
            let Some(i) = f.arr("items").iter().find(|v| v["id"] == d["clip"]) else {
                continue;
            };
            if (!first.is_empty() && d["start"] == 0 && d["chosen"]["asset"] == first)
                || must.iter().any(|m| {
                    i["asset"] == *m && media(f).iter().filter(|v| v["asset"] == *m).count() == 1
                })
            {
                continue;
            }
            let need = studio::span(i);
            let mut seen = HashSet::new();
            let mut candidates = by_term
                .get(d.s("query"))
                .into_iter()
                .flatten()
                .chain(&hits)
                .filter(|v| {
                    !v.s("hash").is_empty() && size(v) as f64 >= need && seen.insert(v.s("id"))
                })
                .collect::<Vec<_>>();
            if let Some(cards) = &refs {
                candidates.sort_by_cached_key(|h| {
                    !review::references(cards, f.s("id"), h.s("asset")).is_null()
                });
            }
            let mut pool = candidates
                .into_iter()
                .take(4)
                .map(choice)
                .collect::<Vec<_>>();
            if pool.is_empty() {
                continue;
            }
            count += 1;
            pool.extend(
                d.arr("alternatives")
                    .iter()
                    .filter(|h| !added.contains(&h["asset"]))
                    .take(4)
                    .cloned(),
            );
            d["alternatives"] = json!(pool);
        }
        let note = if missing > 0 {
            format!("，{missing} 条分析失败")
        } else {
            String::new()
        };
        Ok(format!(
            "新增分析 {} 条{note}，为 {count} 个镜头补充了备选。原审片和锁定状态保持不变。",
            ids.len()
        ))
    }
    pub fn apply_edit(&self, p: &mut V, a: &V) -> Result<bool> {
        let mut f = self.reviewed(p, a.range("revision", -1, 1, i64::MAX)?)?;
        if matches!(a.s("action"), "expect" | "unexpect") {
            crate::quality::mark(p, a)?;
            return Ok(false);
        }
        if matches!(a.s("action"), "check_caption" | "uncheck_caption") {
            review::check_caption(p, &f, a)?;
            return Ok(false);
        }
        let key = id(a.s("clip"))?;
        let n = p
            .arr("decisions")
            .iter()
            .position(|v| v["clip"] == key)
            .context("所选镜头已变化")?;
        let pos = f
            .arr("items")
            .iter()
            .position(|v| v["id"] == key)
            .context("工程内未找到该片段")?;
        let request = a.s("action");
        if request == "feedback" {
            review::feedback(p, n, a)?;
            return Ok(false);
        }
        if matches!(request, "lock" | "unlock") {
            p["decisions"][n]["locked"] = json!(request == "lock");
            return Ok(false);
        }
        let i = &f["items"][pos];
        ensure!(
            request == "replace"
                && !p["decisions"][n].b("locked")
                && !f
                    .arr("tracks")
                    .iter()
                    .any(|t| t["id"] == i["track"] && t.b("locked")),
            "镜头或轨道已锁定，无法替换"
        );
        let shot = self.shot(a.field("shot")?)?;
        ensure!(
            p.arr("sources")
                .iter()
                .any(|s| s["asset"] == shot["asset"] && ok(&s["analysis"]))
                && !p["spec"].arr("exclude").contains(&shot["id"]),
            "镜头必须来自本次授权范围"
        );
        let asset = self.asset(shot.s("asset"))?;
        let reused = if p["spec"].b("avoidUsed") {
            let refs = review::references(&self.film_cards()?, p.s("film"), asset.s("id"));
            ensure!(
                refs.is_null() || a["reuseKey"] == refs["reuseKey"],
                "此素材已在其他工程使用，请刷新备选并明确确认本次复用"
            );
            !refs.is_null()
        } else {
            false
        };
        let need = studio::span(i);
        ensure!(size(&shot) as f64 >= need, "备选镜头时长不足");
        let from = shot.f("start", 0.);
        let to = shot.f("end", 0.) - need;
        let offset = a.f("offset", from + ((to - from) / 2.).floor());
        ensure!(
            a.get("offset").is_none_or(V::is_number) && offset >= from && offset <= to,
            "原片入点超出候选区间"
        );
        ensure!(
            i["asset"] != asset["id"] || i.f("offset", 0.) != offset,
            "镜头没有变化"
        );
        let start = i.n("start", 0);
        merge(
            &mut f["items"][pos],
            json!({"asset":asset["id"],"sha":asset["sha"],"name":asset["title"],"kind":studio::kind(&asset),
   "offset":if offset.fract()==0.{json!(offset as i64)}else{json!(offset)}}),
        );
        studio::validate_source(&f["items"][pos], &asset)?;
        coverage(p, &f)?;
        let old = p["decisions"][n]["chosen"].clone();
        let alternatives = std::iter::once(&old)
            .chain(p["decisions"][n].arr("alternatives"))
            .filter(|v| !v.s("id").is_empty() && v["id"] != shot["id"])
            .take(4)
            .cloned()
            .collect::<Vec<_>>();
        let mut proposed = p.clone();
        clear(
            &mut proposed["decisions"][n],
            &["feedback", "agentSelection"],
        );
        proposed["decisions"][n]["replaced"] = json!(true);
        let mut chosen = choice(&shot);
        if let Some(h) = p["decisions"][n]
            .arr("alternatives")
            .iter()
            .find(|h| h["id"] == shot["id"])
        {
            merge(
                &mut chosen,
                fields(h, &["score", "quality", "semantic", "exact", "evidence"]),
            );
        }
        let reason = if reused {
            "审片后替换 · 已确认复用"
        } else {
            "审片后替换"
        };
        merge(
            &mut proposed["decisions"][n],
            json!({"chosen":chosen,"alternatives":alternatives,"reason":reason,
                "watchCaptions":true,"reused":reused}),
        );
        review::history(
            &mut proposed,
            format!(
                "v{} · {:.2} 秒 · {} → {}{}",
                f.n("revision", 0) + 1,
                start as f64 / 1000.,
                old.s("title"),
                asset.s("title"),
                if reused { "（确认复用）" } else { "" }
            ),
        );
        clear(&mut proposed, &["approved", "approval"]);
        proposed["pendingFilm"] =
            json!({"id":f["id"],"revision":f.n("revision",0)+1,"digest":digest(&f)?});
        proposed["state"] = json!("interrupted");
        self.save_flow(&mut proposed)?;
        let saved = match self.commit_film(&f, false, true, false, None) {
            Ok(f) => f,
            Err(e) => {
                self.save_flow(p)?;
                return Err(e);
            }
        };
        self.sync_film(&mut proposed, &saved)?;
        clear(&mut proposed, &["pendingFilm"]);
        *p = proposed;
        Ok(true)
    }
}
