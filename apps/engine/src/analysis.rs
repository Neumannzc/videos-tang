pub use crate::inference::worker;
use crate::{common::*, inference::decode_floats, studio, task::Lane};
use rusqlite::types::ValueRef;
use std::collections::{HashMap, HashSet};

pub fn run(input: &V, c: &Cancel, lib: Option<&Path>, gpu: Option<&str>) -> Result<V> {
    let mut cmd = crate::process::isolated("/proc/self/exe");
    cmd.arg("--inference");
    if let Some(path) = lib {
        cmd.env("LD_LIBRARY_PATH", std::env::join_paths([path])?)
            .env("TANG_INFERENCE_LIB", path);
    }
    if let Some(uuid) = gpu {
        cmd.env("CUDA_VISIBLE_DEVICES", uuid)
            .env("TANG_CUDA_DEVICE", uuid)
            .env("CUDA_CACHE_DISABLE", "1");
    }
    let mut bytes = Vec::new();
    crate::process::pipe(
        &mut cmd,
        &serde_json::to_vec(input)?,
        c,
        21600,
        if gpu.is_some() || input.b("cuda") {
            0
        } else {
            8192
        },
        |chunk| {
            ensure!(
                bytes.len() + chunk.len() <= 48 * 1024 * 1024,
                "分析结果过大，请分段处理"
            );
            bytes.extend_from_slice(chunk);
            Ok(())
        },
    )?;
    Ok(serde_json::from_slice(&bytes)?)
}
fn builds() -> &'static str {
    static BASE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    BASE.get_or_init(|| {
        sha(concat!(
            "tang-shots/4",
            include_str!("inference.rs"),
            include_str!("../native/inference.c"),
            include_str!("../../../packaging/native/labels.json")
        ))
    })
}
pub fn cache_versions(runtime: &crate::runtime::Runtime) -> V {
    let base = builds();
    let media = runtime.media_signature();
    let visual = sha(format!("{base}/{}", runtime.models.signature("vision")));
    let speech = sha(format!("{base}/{}", runtime.models.signature("voice")));
    json!({"picture":sha(format!("{base}/{media}")),"vision":sha(format!("{visual}/{media}")),
           "voice":sha(format!("{speech}/{media}")),"text":visual})
}
fn signature(keys: &V, vision: bool, voice: bool) -> String {
    format!(
        "{}/{}",
        keys.s(if vision { "vision" } else { "picture" }),
        if voice { keys.s("voice") } else { "-" }
    )
}
pub fn similar(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if a.len() != 22 || b.len() != 22 || !a.is_ascii() || !b.is_ascii() {
        return false;
    }
    let bits = |x: &str| u64::from_str_radix(&x[..16], 16).ok();
    let (Some(x), Some(y)) = (bits(a), bits(b)) else {
        return false;
    };
    if (x ^ y).count_ones() > 5 {
        return false;
    }
    for n in [16, 18, 20] {
        let channel = |s: &str| u8::from_str_radix(&s[n..n + 2], 16).ok();
        let (Some(x), Some(y)) = (channel(a), channel(b)) else {
            return false;
        };
        if x.abs_diff(y) > 24 {
            return false;
        }
    }
    true
}
fn round(n: f64) -> f64 {
    (n * 10000.).round() / 10000.
}
fn cue_slice(cue: &V, start: f64, end: f64) -> String {
    let text = cue.s("text");
    let marks = cue.arr("onsets");
    if marks.is_empty() || marks.len() != text.chars().count() {
        return text.to_string();
    }
    let s = text
        .chars()
        .zip(marks)
        .filter_map(|(ch, at)| {
            let t = at.as_f64()?;
            (t >= start && t < end).then_some(ch)
        })
        .collect::<String>();
    s.trim_start_matches(|c: char| c.is_whitespace() || "，。！？；,!?".contains(c))
        .trim_end()
        .to_string()
}
fn quality(s: &V) -> f64 {
    let light = s.f("light", 36.);
    let exposure = (light.min(255. - light) / 48.).clamp(0., 1.);
    let detail = (s.f("sharpness", 15.4) / 22.).clamp(0., 1.);
    let length = ((s.f("end", 0.) - s.f("start", 0.)) / 1500.).clamp(0., 1.);
    round(
        (0.24 + 0.27 * exposure + 0.23 * detail + 0.26 * length
            - if s.b("dark") { 0.55 } else { 0. }
            - if s.b("blur") { 0.42 } else { 0. })
        .clamp(0., 1.),
    )
}
fn embedding(s: &V) -> Result<Option<Vec<u8>>> {
    if s["vector"].is_null() {
        return Ok(None);
    }
    let data = if let Some(text) = s["vector"].as_str() {
        decode_floats(text)?
    } else {
        serde_json::from_value::<Vec<f32>>(s["vector"].clone())?
    };
    ensure!(
        data.len() == 512 && data.iter().all(|n| n.is_finite() && n.abs() < 1.002),
        "向量内容无效"
    );
    Ok(Some(data.iter().flat_map(|n| n.to_le_bytes()).collect()))
}
fn orient(a: &V) -> &'static str {
    let (w, h) = (a.n("width", 0), a.n("height", 0));
    if w == 0 {
        "audio"
    } else if w > h {
        "landscape"
    } else if w < h {
        "portrait"
    } else {
        "square"
    }
}
fn dot(bytes: &[u8], vec: &[f32]) -> f64 {
    if bytes.len() != 2048 || vec.len() != 512 {
        return 0.;
    }
    let mut sums = [0f32; 8];
    for (px, v) in bytes.chunks_exact(32).zip(vec.chunks_exact(8)) {
        for i in 0..8 {
            sums[i] += f32::from_le_bytes(px[4 * i..4 * i + 4].try_into().unwrap()) * v[i];
        }
    }
    let res = sums.iter().sum::<f32>();
    if res.is_finite() {
        round((res as f64).clamp(0., 1.))
    } else {
        0.
    }
}
impl Engine {
    pub fn insight(&self, k: &str) -> Result<V> {
        self.one("SELECT i.data FROM insights i JOIN assets a ON a.id=i.asset WHERE a.id=? AND a.sha=json_extract(i.data,'$.sha')",[id(k)?])
    }
    fn load_features(&self, k: &str) -> Result<V> {
        let mut data = self.insight(k)?;
        if !data.b("vision") {
            return Ok(data);
        }
        let db = lock(&self.db);
        let mut st = db.prepare("SELECT embedding FROM shots WHERE id=?")?;
        for shot in data["shots"].as_array_mut().context("镜头记录无效")? {
            if let Ok(bytes) = st.query_row([shot.s("id")], |r| r.get::<_, Vec<u8>>(0)) {
                use base64::Engine as _;
                shot["vector"] = json!(base64::engine::general_purpose::STANDARD.encode(bytes));
            }
        }
        Ok(data)
    }
    fn write_features(&self, a: &V, mut data: V, threshold: f64, engine: &str) -> Result<V> {
        let key = a.s("id");
        ensure!(
            data["shots"].is_array()
                && data["subtitles"].is_array()
                && data.arr("shots").len() <= 4096,
            "分析结果格式异常"
        );
        merge(&mut data, json!({"asset":key,"sha":a["sha"],"at":now()}));
        let mut cues = data.arr("subtitles").to_vec();
        cues.sort_by_key(|s| s.n("start", 0));
        let mut items = data.arr("shots").to_vec();
        if items.is_empty() {
            items=cues.iter().map(|cue|json!({"start":cue["start"],"end":cue["end"],"hash":"","label":cue["text"],"tags":[],"dark":false,"blur":false})).collect();
        }
        let mut vectors = vec![];
        for (index, s) in items.iter_mut().enumerate() {
            let prefix = format!(
                "{}/{}/{}/{}/",
                key,
                a.s("sha"),
                s.n("start", 0),
                s.n("end", 0)
            );
            s["id"] = json!(&sha(prefix + s.name("hash", &format!("voice-{index}")))[..32]);
            s["quality"] = json!(quality(s));
            ensure!(
                s.n("start", -1) >= 0
                    && s.n("end", 0) > s.n("start", 0)
                    && s.n("end", 0) <= a.n("duration", 0)
                    && s["tags"].is_array(),
                "镜头时间超出原片"
            );
            let bytes = embedding(s)?;
            ensure!(!data.b("vision") || bytes.is_some(), "图文向量不完整");
            vectors.push(bytes);
            s.as_object_mut().unwrap().remove("vector");
        }
        if !data.arr("shots").is_empty() {
            data["shots"] = V::Array(items.clone());
        }
        let mut card = fields(
            &data,
            &["asset", "sha", "at", "category", "tags", "vision", "voice"],
        );
        merge(
            &mut card,
            json!({"clips":data.arr("shots").len(),"captions":cues.len()}),
        );
        self.verify()?;
        let mut db = lock(&self.db);
        let tx = db.transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO insights VALUES(?,?,?)",
            params![key, data.to_string(), card.to_string()],
        )?;
        tx.execute(
            "INSERT INTO shot_sets VALUES(?,?,?,?,?,?)",
            params![
                key,
                a.s("sha"),
                engine,
                threshold,
                data.b("vision"),
                data.b("voice")
            ],
        )?;
        {
            let mut st=tx.prepare("INSERT INTO shots(id,asset,t0,t1,hash,label,tags,words,dark,blur,quality,light,sharpness,motion,embedding) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)")?;
            let mut pos = 0;
            for (s, embed) in items.iter().zip(vectors) {
                let (start, end) = (s.n("start", 0), s.n("end", 0));
                while pos < cues.len() && cues[pos].n("end", 0) <= start {
                    pos += 1
                }
                let words = cues[pos..]
                    .iter()
                    .take_while(|v| v.n("start", 0) < end)
                    .filter(|v| v.n("end", 0) > start)
                    .map(|v| cue_slice(v, start as f64, end as f64))
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_lowercase();
                st.execute(params![
                    s.s("id"),
                    key,
                    start,
                    end,
                    s.s("hash"),
                    s.s("label"),
                    s["tags"].to_string(),
                    words,
                    s.b("dark"),
                    s.b("blur"),
                    s.f("quality", 0.),
                    s["light"].as_f64(),
                    s["sharpness"].as_f64(),
                    s["motion"].as_f64(),
                    embed
                ])?;
            }
        }
        tx.commit()?;
        Ok(data)
    }
    pub fn analyze(&self, k: &str, spec: &V, c: &Cancel) -> Result<V> {
        let a = self.asset(k)?;
        ensure!(
            spec["sha"].is_null() || a["sha"] == spec["sha"],
            "原片版本已变化"
        );
        let file = self.verified(&a, c)?;
        let old = self.insight(k).unwrap_or_default();
        let threshold = spec.f("threshold", 30.);
        ensure!((3.0..=95.).contains(&threshold), "切镜阈值无效");
        let vision = a.n("width", 0) > 0
            && (spec.b("vision") || old.b("vision") && self.runtime.available("vision"));
        let voice =
            a.b("audio") && (spec.b("voice") || old.b("voice") && self.runtime.available("voice"));
        let keys = cache_versions(&self.runtime);
        let mut pictures = None;
        let mut speech = None;
        let mut complete = None;
        let has_picture = a.n("width", 0) > 0;
        if !spec.b("force") {
            let db = lock(&self.db);
            let mut st = db.prepare(
                "SELECT s.asset,s.engine,s.threshold,s.vision,s.voice FROM shot_sets s
    JOIN assets a ON a.id=s.asset AND a.sha=s.sha WHERE s.sha=? ORDER BY s.asset=? DESC",
            )?;
            let mut rows = st.query(params![a.s("sha"), k])?;
            while let Some(row) = rows.next()? {
                let asset = row.get::<_, String>(0)?;
                let engine = row.get::<_, String>(1)?;
                let Some((image_id, voice_id)) = engine.split_once('/') else {
                    continue;
                };
                let seen = row.get::<_, bool>(3)?;
                let heard = row.get::<_, bool>(4)?;
                let same_picture = (!vision || seen)
                    && row.get::<_, f64>(2)? == threshold
                    && image_id == keys.s(if seen { "vision" } else { "picture" });
                let same_speech = heard && voice_id == keys.s("voice");
                if same_picture && pictures.is_none() {
                    pictures = Some(asset.clone());
                }
                if same_speech && speech.is_none() {
                    speech = Some(asset.clone());
                }
                if same_picture && (!voice && !heard || same_speech) {
                    complete = Some(asset);
                    break;
                }
            }
        }
        // Never lose a richer result when adding an independent analysis track.
        let reused = complete.is_some();
        let reuse_images = has_picture && pictures.is_some();
        let reuse_voice = voice && speech.is_some();
        let data = if complete.as_deref() == Some(k) {
            old
        } else {
            let mut data = if let Some(other) = complete {
                self.load_features(&other)?
            } else {
                let media = self.runtime.ff("ffmpeg", c)?;
                let mut req = json!({"op":"analyze","file":file,"ff":Path::new(media.get_program()),"duration":a["duration"],"picture":picture(&file),
     "width":if reuse_images{0}else{a.n("width",0)},"threshold":threshold});
                if vision && !reuse_images {
                    let labels = self.runtime.resources.join("connectors/labels.json");
                    ensure!(
                        hash_file(&labels)?
                            == serde_json::from_str::<V>(include_str!(
                                "../../../packaging/native/parts.json"
                            ))?["connectors"]["labels.json"],
                        "标签库有变化"
                    );
                    req["vision"] = json!(true);
                    req["labels"] = json!(labels);
                }
                if voice && !reuse_voice {
                    req["voice"] = json!(true);
                }
                let mut result = if req.n("width", 0) > 0 || req.b("voice") {
                    self.runtime.models.infer(req, c)?
                } else {
                    json!({"shots":[],"subtitles":[],"tags":[],"category":"音频"})
                };
                if let Some(src) = pictures {
                    merge(
                        &mut result,
                        fields(
                            &self.load_features(&src)?,
                            &["shots", "category", "tags", "vision"],
                        ),
                    );
                }
                if reuse_voice {
                    result["subtitles"] =
                        self.insight(speech.as_deref().unwrap())?["subtitles"].clone();
                }
                result
            };
            data["vision"] = json!(vision || data.b("vision"));
            data["voice"] = json!(voice || data.b("voice"));
            ensure!(
                self.verified(&self.asset(k)?, c)? == file && keys == cache_versions(&self.runtime),
                "分析期间素材或媒体工具已变更"
            );
            let stamp = signature(&keys, data.b("vision"), data.b("voice"));
            self.write_features(&a, data, threshold, &stamp)?
        };
        self.refresh();
        let shots = data.arr("shots").len();
        let captions = data.arr("subtitles").len();
        Ok(
            json!({"asset":k,"reused":reused,"reusedPicture":reuse_images,"reusedVoice":reuse_voice,"shots":shots,"captions":captions,
   "message":format!("{}{} 个镜头，{} 条字幕",if reused{"复用分析 · "}else{""},shots,captions)}),
        )
    }
    fn vectors(&self, terms: &[String], c: &Cancel) -> Result<Vec<Vec<f32>>> {
        let mut result = vec![vec![]; terms.len()];
        let mut missing = vec![];
        let signature = self.runtime.models.signature("vision");
        let visual = sha(format!("{}/{signature}", builds()));
        let key = |q: &str| sha(format!("{visual}/text/{q}"));
        for (i, term) in terms.iter().enumerate() {
            if term.is_empty() {
                continue;
            }
            if let Some(s) = lock(&self.db)
                .query_row(
                    "SELECT data FROM cached_steps WHERE kind='query' AND fingerprint=?",
                    [key(term)],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
            {
                result[i] = decode_floats(&s)?;
            } else {
                missing.push((i, term))
            }
        }
        if !missing.is_empty() {
            let response = self.runtime.models.infer(
                json!({"op":"text","vision":true,"queries":missing.iter().map(|v|v.1).collect::<Vec<_>>()}),
                c,
            )?;
            ensure!(
                self.runtime.models.signature("vision") == signature,
                "模型已切换，请重试"
            );
            let mut db = lock(&self.db);
            let tx = db.transaction()?;
            for (n, (pos, term)) in missing.into_iter().enumerate() {
                let bytes = response[n].as_str().context("未得到检索向量")?;
                result[pos] = decode_floats(bytes)?;
                tx.execute(
                    "INSERT OR REPLACE INTO cached_steps VALUES(?,'query',?)",
                    params![key(term), bytes],
                )?;
            }
            tx.execute("DELETE FROM cached_steps WHERE kind='query' AND rowid NOT IN (SELECT rowid FROM cached_steps WHERE kind='query' ORDER BY rowid DESC LIMIT 160)",[])?;
            tx.commit()?;
        }
        Ok(result)
    }
    pub fn find(&self, terms: &[String], opt: &V, c: &Cancel) -> Result<Vec<Vec<V>>> {
        c.check()?;
        ensure!(
            (1..=32).contains(&terms.len()) && terms.iter().all(|q| q.chars().count() <= 240),
            "每次最多 32 组关键词，每组不超过 240 字"
        );
        let qs = terms
            .iter()
            .map(|q| q.trim().to_lowercase())
            .collect::<Vec<_>>();
        for k in ["ids", "exclude"] {
            ensure!(opt.get(k).is_none_or(V::is_array), "筛选条件无效");
            for value in opt.arr(k) {
                id(value.as_str().unwrap_or_default())?;
            }
        }
        for k in ["clean", "unique", "avoidUsed"] {
            ensure!(opt.get(k).is_none_or(V::is_boolean), "筛选条件无效");
        }
        let max = opt.range("max", 60, 1, 2000)? as usize;
        let length = opt
            .range("minDuration", 0, 0, 86400000)?
            .max(if opt.b("clean") { 240 } else { 1 });
        let minimum = opt.f("minQuality", 0.);
        let ratio = opt.f("targetRatio", 0.);
        ensure!(
            (0.0..=1.).contains(&minimum) && (ratio == 0. || (0.01..=100.).contains(&ratio)),
            "筛选范围无效"
        );
        let filter = opt.s("orientation");
        ensure!(
            matches!(filter, "" | "landscape" | "portrait" | "square" | "audio"),
            "画面方向无效"
        );
        let exclude = opt
            .arr("exclude")
            .iter()
            .filter_map(V::as_str)
            .collect::<HashSet<_>>();
        let mut used = HashSet::new();
        if opt.b("avoidUsed") {
            for row in self.film_cards()?.as_array().unwrap() {
                for asset in row.arr("sources") {
                    used.insert(asset.as_str().unwrap_or_default().to_owned());
                }
            }
        }
        let mut assets = self.matching(&fields(opt, &["ids", "project"]))?;
        assets.retain(|a| {
            !used.contains(a.s("id"))
                && (filter.is_empty() || filter == orient(a))
                && self.live(a).is_ok()
        });
        let current = cache_versions(&self.runtime);
        let sets = {
            let db = lock(&self.db);
            let mut st=db.prepare("SELECT asset,vision,engine FROM shot_sets s JOIN assets a ON a.id=s.asset AND s.sha=a.sha")?;
            let rows = st
                .query_map([], |r| {
                    let stamp = r.get::<_, String>(2)?;
                    let compatible = stamp
                        .split_once('/')
                        .is_some_and(|(v, _)| v == current.s("vision"));
                    Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)? && compatible))
                })?
                .collect::<rusqlite::Result<HashMap<_, _>>>()?;
            rows
        };
        assets.retain(|a| sets.contains_key(a.s("id")));
        let need = qs.iter().any(|q| !q.is_empty()) && assets.iter().any(|a| sets[a.s("id")]);
        let vectors = if need && self.runtime.available("vision") {
            self.vectors(&qs, c)?
        } else {
            vec![vec![]; qs.len()]
        };
        let mut result: Vec<Vec<V>> = vec![vec![]; qs.len()];
        let unique = opt.b("unique");
        let vector = if need { "embedding" } else { "NULL" };
        let sql=format!("SELECT id,t0,t1,hash,label,tags,words,dark,blur,quality,light,sharpness,motion,{vector} FROM shots WHERE asset=? AND quality>=? AND t1-t0>=? {} ORDER BY t0,rowid",if opt.b("clean"){"AND dark=0 AND blur=0"}else{""});
        for a in &assets {
            c.check()?;
            let material = ["title", "topic", "sub", "author", "note"]
                .map(|k| a.s(k))
                .join(" ")
                .to_lowercase();
            let fit = if ratio > 0. && a.n("width", 0) > 0 {
                let aspect = a.f("width", 0.) / a.f("height", 1.);
                (aspect / ratio).min(ratio / aspect)
            } else {
                1.
            };
            let db = lock(&self.db);
            let mut st = db.prepare_cached(&sql)?;
            let compatible = sets[a.s("id")];
            let mut rows = st.query(params![a.s("id"), minimum, length])?;
            while let Some(row) = rows.next()? {
                c.check()?;
                let key = row.get_ref(0)?.as_str()?;
                if exclude.contains(key) {
                    continue;
                }
                let hash = row.get_ref(3)?.as_str()?;
                let label = row.get_ref(4)?.as_str()?;
                let tags = row.get_ref(5)?.as_str()?;
                let text = row.get_ref(6)?.as_str()?;
                let quality = row.get::<_, f64>(9)?;
                let bytes = match row.get_ref(13)? {
                    ValueRef::Blob(s) if compatible => s,
                    _ => &[][..],
                };
                let title = if label
                    .bytes()
                    .chain(tags.bytes())
                    .any(|b| b.is_ascii_uppercase())
                {
                    Some(format!("{label} {tags}").to_lowercase())
                } else {
                    None
                };
                for (q_index, q) in qs.iter().enumerate() {
                    let semantic = dot(bytes, &vectors[q_index]);
                    let exact = if q.is_empty() {
                        None
                    } else if text.contains(q) {
                        Some("caption")
                    } else if label.contains(q)
                        || tags.contains(q)
                        || title.as_ref().is_some_and(|s| s.contains(q))
                    {
                        Some("tag")
                    } else if material.contains(q) {
                        Some("asset")
                    } else {
                        None
                    };
                    if !q.is_empty() && exact.is_none() && semantic < 0.32 {
                        continue;
                    }
                    let score = round(if q.is_empty() {
                        0.84 * quality + 0.16 * fit
                    } else {
                        (if exact.is_some() {
                            0.80 + 0.1 * semantic
                        } else {
                            0.79 * semantic
                        }) + 0.075 * quality
                            + 0.025 * fit
                    });
                    let list = &mut result[q_index];
                    if list.len() == max && list.last().unwrap().f("score", 0.) >= score {
                        continue;
                    }
                    if unique && !hash.is_empty() {
                        if let Some(n) = list.iter().position(|v| similar(v.s("hash"), hash)) {
                            if list[n].f("score", 0.) >= score {
                                continue;
                            }
                            list.remove(n);
                        }
                    }
                    let hit = json!({"asset":a["id"],"title":a["title"],"id":key,"start":row.get::<_,i64>(1)?,"end":row.get::<_,i64>(2)?,
      "hash":hash,"label":label,"tags":serde_json::from_str::<V>(tags)?,"dark":row.get::<_,bool>(7)?,"blur":row.get::<_,bool>(8)?,
      "quality":quality,"light":row.get::<_,Option<f64>>(10)?,"sharpness":row.get::<_,Option<f64>>(11)?,"motion":row.get::<_,Option<f64>>(12)?,
      "orientation":orient(a),"score":score,"semantic":semantic,"exact":exact});
                    let mut hit = hit;
                    if opt.b("explain") {
                        let evidence = match exact {
                            Some("caption") => text
                                .split_once(q.as_str())
                                .map(|(before, after)| {
                                    let mut lead =
                                        before.chars().rev().take(14).collect::<Vec<_>>();
                                    lead.reverse();
                                    format!(
                                        "{}{}{}",
                                        lead.into_iter().collect::<String>(),
                                        q,
                                        after.chars().take(14).collect::<String>()
                                    )
                                })
                                .unwrap_or_default(),
                            Some("asset") => [
                                ("title", "名称"),
                                ("topic", "分类"),
                                ("sub", "子分类"),
                                ("author", "作者"),
                                ("note", "笔记"),
                            ]
                            .into_iter()
                            .find(|(k, _)| a.s(k).to_lowercase().contains(q))
                            .map(|(k, label)| {
                                format!("{label} · {}", a.s(k).chars().take(80).collect::<String>())
                            })
                            .unwrap_or_default(),
                            Some("tag") => hit
                                .arr("tags")
                                .iter()
                                .filter_map(V::as_str)
                                .find(|t| t.to_lowercase().contains(q))
                                .unwrap_or(label)
                                .to_string(),
                            _ => label.to_string(),
                        };
                        hit["evidence"] = json!(evidence.chars().take(200).collect::<String>());
                    }
                    let n = list.partition_point(|v| v.f("score", 0.) >= score);
                    list.insert(n, hit);
                    list.truncate(max);
                }
            }
        }
        if !unique {
            for list in &mut result {
                for n in 1..list.len() {
                    let hash = list[n].s("hash");
                    if !hash.is_empty() && list[..n].iter().any(|v| similar(hash, v.s("hash"))) {
                        list[n]["duplicate"] = json!(true);
                    }
                }
            }
        }
        c.check()?;
        Ok(result)
    }
    pub fn shot(&self, key: &str) -> Result<V> {
        let k = lock(&self.db)
            .query_row("SELECT asset FROM shots WHERE id=?", [id(key)?], |r| {
                r.get::<_, String>(0)
            })
            .optional()?
            .context("镜头已失效，请重新检索")?;
        let a = self.asset(&k)?;
        self.live(&a)?;
        let mut shot = self
            .insight(&k)?
            .arr("shots")
            .iter()
            .find(|s| s["id"] == key)
            .cloned()
            .context("未找到画面")?;
        merge(
            &mut shot,
            json!({"asset":k,"title":a["title"],"orientation":orient(&a)}),
        );
        Ok(shot)
    }
    pub fn add_subtitles(&self, film: &mut V, i: &V) -> Result<usize> {
        if i.b("freeze") {
            return Ok(0);
        }
        let Ok(data) = self.insight(i.s("asset")) else {
            return Ok(0);
        };
        let mut cnt = 0;
        for cue in data.arr("subtitles") {
            let a = studio::position(i, cue.f("start", 0.)).round() as i64;
            let b = studio::position(i, cue.f("end", 0.)).round() as i64;
            if a == b {
                continue;
            }
            let offset = i.f("offset", 0.);
            let words = cue_slice(cue, offset, offset + studio::span(i));
            if words.is_empty() {
                continue;
            }
            studio::caption(
                film,
                i.n("start", 0) + a.min(b),
                i.n("start", 0) + a.max(b),
                &words,
            )?;
            cnt += 1;
        }
        Ok(cnt)
    }
    pub fn rough_plan(&self, b: &V, c: &Cancel) -> Result<V> {
        let name = text(b.name("name", "智能粗剪"), 80)?;
        let requested = bounded((b.f("seconds", 30.) * 1000.).round() as i64, 500, 3600000)?;
        let count = b.range("count", 8, 1, 100)? as usize;
        ensure!(
            requested >= 120 * count as i64
                && b.arr("queries").len() <= 32
                && b.arr("chosen").len() <= count
                && b.s("title").chars().count() <= 240,
            "请检查镜头数、关键词和目标时长"
        );
        ensure!(
            b.get("queries").is_none_or(|a| a.is_array()
                && a.as_array().unwrap().iter().all(|s| s
                    .as_str()
                    .is_some_and(|v| !v.trim().is_empty() && v.chars().count() <= 240)))
                && b.get("chosen").is_none_or(V::is_array),
            "检索词或已选范围无效"
        );
        ensure!(
            b.arr("queries").len() <= count,
            "每组检索词至少需要一个镜头"
        );
        let (w, h) = format_size(b.name("ratio", "9:16"))?;
        let mut film = studio::project(name, w, h, 30.);
        let mut notes = vec![];
        let mut shots = vec![];
        let mut queries = b
            .arr("queries")
            .iter()
            .filter_map(V::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(String::from)
            .collect::<Vec<_>>();
        if !b.arr("chosen").is_empty() {
            for sel in b.arr("chosen") {
                let a = self.asset(sel.s("asset"))?;
                self.live(&a)?;
                let mut shot = self
                    .insight(a.s("id"))?
                    .arr("shots")
                    .iter()
                    .find(|s| {
                        s["start"] == sel["start"]
                            && (sel["end"].is_null() || sel["end"] == s["end"])
                    })
                    .cloned()
                    .context("镜头已变化，请重新选择")?;
                merge(
                    &mut shot,
                    json!({"score":1,"title":a["title"],"asset":a["id"]}),
                );
                shots.push(shot);
            }
        } else {
            if queries.is_empty() {
                queries.push(String::new());
            }
            let mut opt = json!({"clean":true,"max":500});
            merge(&mut opt, fields(b, &["ids", "project"]));
            let groups = self.find(&queries, &opt, c)?;
            for n in 0..count {
                let k = n * queries.len() / count;
                if let Some(candidate) = groups[k].iter().find(|i| {
                    !i.s("hash").is_empty()
                        && !shots.iter().any(|v| similar(v.s("hash"), i.s("hash")))
                }) {
                    shots.push(candidate.clone());
                } else if !queries[k].is_empty() {
                    let detail = format!("缺少「{}」的独立镜头", queries[k]);
                    if !notes.contains(&detail) {
                        notes.push(detail);
                    }
                }
            }
        }
        ensure!(!shots.is_empty(), "没有足够匹配的清晰镜头，请先分析素材");
        if shots.len() < count {
            notes.push(format!("可用镜头 {} / {count}", shots.len()));
        }
        let limits = shots
            .iter()
            .map(|s| s.n("end", 0) - s.n("start", 0))
            .collect::<Vec<_>>();
        let (assigned, left) = allocate_lengths(&limits, requested);
        if left > 0 {
            notes.push(format!(
                "素材时长不足，实际可剪 {:.2} 秒",
                (requested - left) as f64 / 1000.
            ));
        }
        let mut at = 0;
        let len = shots.len();
        for (n, s) in shots.iter_mut().enumerate() {
            let a = self.asset(s.s("asset"))?;
            let length = assigned[n];
            let offset = s.n("start", 0) + (limits[n] - length) / 2;
            let mut i = studio::item(film["tracks"][0].s("id"), at, length, Some(&a));
            merge(
                &mut i,
                json!({"offset":offset,"fit":"cover","silent":b["silent"].as_bool().unwrap_or(true)}),
            );
            merge(s, json!({"usedStart":offset,"usedEnd":offset+length}));
            if b["fade"].as_bool().unwrap_or(true) {
                let ms = ((length + 2) / 4).clamp(1, 380);
                merge(
                    &mut i,
                    json!({"intro":if n==0{"fade"}else{"dissolve"},"outro":if n+1==len{"fade"}else{"cut"},"introMs":ms,"outroMs":ms,"fadeIn":ms,"fadeOut":ms}),
                );
            }
            film["markers"]
                .as_array_mut()
                .unwrap()
                .push(json!({"at":at,"name":s.s("label").chars().take(128).collect::<String>()}));
            if b.b("captions") {
                self.add_subtitles(&mut film, &i)?;
            }
            film["items"].as_array_mut().unwrap().push(i);
            at += length;
        }
        add_title(
            &mut film,
            b.s("title"),
            at,
            b["fade"].as_bool().unwrap_or(true),
        )?;
        film["note"] = json!(format!("{}  {}", queries.join(" / "), notes.join(" · "))
            .chars()
            .take(2048)
            .collect::<String>());
        studio::validate(&film)?;
        Ok(json!({"film":film,"shots":shots,"requested":requested,"actual":at,"notes":notes}))
    }
    pub fn analysis_action(self: &Arc<Self>, method: &str, a: &V) -> Result<V> {
        let c = Cancel::new();
        match method{
   "cards"=>Ok(json!(self.list("SELECT summary FROM insights i JOIN assets a ON a.id=i.asset AND a.trashed=0 AND a.sha=json_extract(i.summary,'$.sha')",[])?)),
   "clear"=>{ensure!(!self.busy(),"请等待分析任务完成");lock(&self.db).execute("DELETE FROM insights WHERE asset=?",[id(a.s("id"))?])?;self.refresh();Ok(json!(true))}
   "insight"=>{self.asset(a.s("id"))?;Ok(self.insight(a.s("id")).unwrap_or_default())}
   "analyze_assets"=>{
    let mut spec=fields(a,&["ids","threshold","vision","voice","force"]);spec["action"]=json!("analyze");self.batch(&spec,a)
   }
   "semantic_search"=>{
    ensure!(a.get("query").is_none_or(V::is_string)&&a.get("options").is_none_or(V::is_object),"检索参数无效");
    let _slot=self.jobs.enter(Lane::Analyze,&c)?;
    Ok(json!(self.find(&[a.s("query").to_string()],&a["options"],&c)?.remove(0)))
   }
   "plan_video"=>{let _slot=self.jobs.enter(Lane::Analyze,&c)?;self.rough_plan(a,&c)}
   _=>bail!("未知分析命令")
  }
    }
}
pub fn allocate_lengths(limits: &[i64], requested: i64) -> (Vec<i64>, i64) {
    let mut assigned = vec![0; limits.len()];
    let mut left = requested;
    while left > 0 {
        let n = (0..limits.len())
            .filter(|i| limits[*i] > assigned[*i])
            .count() as i64;
        if n == 0 {
            break;
        }
        let step = (left + n - 1) / n;
        for (i, &max) in limits.iter().enumerate() {
            let add = (max - assigned[i]).clamp(0, step.min(left));
            assigned[i] += add;
            left -= add;
        }
    }
    (assigned, left)
}
pub fn format_size(r: &str) -> Result<(i64, i64)> {
    Ok(match r {
        "9:16" => (1080, 1920),
        "16:9" => (1920, 1080),
        "1:1" => (1080, 1080),
        "3:4" => (1080, 1440),
        "4:3" => (1280, 960),
        _ => bail!("不支持的画面比例"),
    })
}
pub fn add_title(f: &mut V, title: &str, at: i64, fade: bool) -> Result<()> {
    if !title.trim().is_empty() {
        studio::caption(f, 0, at.min(3000), title.trim())?;
        let t = f["items"].as_array_mut().unwrap().last_mut().unwrap();
        t["textRole"] = json!("title");
        t["y"] = json!(-28);
        t["style"]["size"] = json!(6);
        t["style"]["box"] = json!(48);
        if fade {
            t["intro"] = json!("fade");
            t["outro"] = json!("fade");
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duration() {
        assert_eq!(
            allocate_lengths(&[200, 500, 800], 1200),
            (vec![200, 500, 500], 0)
        );
        assert_eq!(allocate_lengths(&[500, 600], 1200), (vec![500, 600], 100));
    }
    #[test]
    fn dedup() {
        assert!(similar("ffff000000000000123400", "f0ff000000000000123401"));
        assert!(!similar("0000000000000000ff0000", "0000000000000000000000"))
    }
}
