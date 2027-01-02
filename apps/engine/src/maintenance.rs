use crate::{
    catalog::{base, link, stamp, store},
    common::*,
};
use rusqlite::{Connection, OpenFlags};
use std::{
    collections::{HashMap, HashSet},
    os::unix::fs::MetadataExt,
};
fn meta_for(rel: &Path) -> Result<V> {
    ensure!(media_file(rel), "媒体扩展名不支持");
    let pieces = rel
        .iter()
        .map(|v| v.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    ensure!(pieces.len() >= 2, "路径无效");
    let parents = &pieces[1..pieces.len() - 1];
    let name = rel.file_stem().unwrap_or_default().to_string_lossy();
    let mut meta = json!({"title":name,"kind":"raw","file":rel});
    if pieces[0] == CLIP {
        meta["kind"] = json!("clip");
        meta["topic"] = json!(parents.first().map(String::as_str).unwrap_or("未分类"));
        meta["sub"] = json!(parents.get(1).map(String::as_str).unwrap_or(""));
    } else {
        ensure!(pieces[0] == RAW, "请从素材库选择文件");
        let cat = parents
            .get(1)
            .or(parents.first())
            .map(String::as_str)
            .unwrap_or("未分类");
        meta["topic"] = json!(regex::Regex::new(r"^\d{4}-\d\d-\d\d_")?.replace(cat, ""));
        if parents.len() >= 2 {
            meta["site"] = json!(parents[0]);
        }
        if let Some(m) =
            regex::Regex::new(r"^(BV[a-zA-Z0-9]{10})_p([1-9]\d{0,4}) - (.+)$")?.captures(&name)
        {
            let bv = &m[1];
            let page = m[2].parse::<i64>()?;
            merge(
                &mut meta,
                json!({"bvid":bv,"page":page,"site":"B站","title":&m[3],"origin":format!("B站:{bv}:{page}"),"url":format!("https://www.bilibili.com/video/{bv}/?p={page}")}),
            )
        }
    }
    Ok(meta)
}
fn legacy_assignment(source: &str, name: &str) -> Option<V> {
    // The old viewer writes a const followed by plain JSON. Its notes file
    // starts with an explanatory comment. Never evaluate the script.
    let mut rest = source.trim_start_matches('\u{feff}').trim_start();
    loop {
        if let Some(comment) = rest.strip_prefix("//") {
            rest = comment
                .split_once(['\n', '\r', '\u{2028}', '\u{2029}'])?
                .1
                .trim_start();
        } else if let Some(comment) = rest.strip_prefix("/*") {
            rest = comment.split_once("*/")?.1.trim_start();
        } else {
            break;
        }
    }
    let (key, data) = rest.split_once('=')?;
    if key.split_whitespace().ne(["const", name]) {
        return None;
    }
    let value: V = serde_json::from_str(data.trim().trim_end_matches(';')).ok()?;
    match name {
        "catalog" if value.is_array() => Some(value),
        "extras" if value.is_object() => Some(value),
        _ => None,
    }
}
fn old_extra(path: PathBuf, name: &str, issues: &mut Vec<String>) -> V {
    use std::io::Read;
    if matches!(path.try_exists(), Ok(false)) {
        return V::Null;
    }
    let mut source = String::new();
    let result = open_regular(&path).ok().and_then(|file| {
        let bytes = file.take(MAX_JSON).read_to_string(&mut source).ok()?;
        if bytes as u64 >= MAX_JSON {
            return None;
        }
        legacy_assignment(&source, name)
    });
    result.unwrap_or_else(|| {
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        issues.push(format!("无法读取 {file}，部分笔记、评论或作品信息可能缺失"));
        V::Null
    })
}
fn read_legacy(root: &Path) -> Result<V> {
    let mut rows = vec![];
    let mut issues = vec![];
    let catalog = inside(root, "bilibili-materials/索引.jsonl")?;
    if catalog.is_file() {
        ensure!(fs::metadata(&catalog)?.len() < MAX_JSON * 4, "旧版索引过大");
        let notes = old_extra(
            inside(root, "bilibili-materials/assets/notes.js")?,
            "extras",
            &mut issues,
        );
        let videos = old_extra(
            inside(root, "bilibili-materials/assets/videos.js")?,
            "catalog",
            &mut issues,
        );
        let bv = regex::Regex::new(r"^BV[A-Za-z0-9]{10}$")?;
        for (index, line) in fs::read_to_string(catalog)?.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let r = (|| -> Result<V> {
                let mut row: V = serde_json::from_str(line)?;
                if let Some(part) = row["page"].as_str() {
                    ensure!(
                        !part.starts_with('0') && part.bytes().all(|b| b.is_ascii_digit()),
                        "分 P 无效"
                    );
                    row["page"] = json!(part.parse::<i64>().context("分 P 无效")?);
                }
                let page = row.range("page", 0, 1, 100000)?;
                ensure!(bv.is_match(row.s("bvid")), "作品编号无效");
                let rel = Path::new(row.field("path")?);
                ensure!(
                    rel.starts_with("视频") && media_file(rel),
                    "旧版原片路径无效"
                );
                let src = inside(&root.join("bilibili-materials"), rel)?;
                let k = if page == 1 {
                    row.s("bvid").to_string()
                } else {
                    format!("{}:{page}", row.s("bvid"))
                };
                let mut meta = videos
                    .as_array()
                    .and_then(|l| l.iter().find(|v| v["key"] == k))
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                merge(&mut meta, row);
                merge(&mut meta, notes[&k].clone());
                if meta["note"].is_object() {
                    let note = &meta["note"];
                    let mut lines = ["point", "story", "why", "observation"]
                        .iter()
                        .map(|f| note.s(f).to_string())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>();
                    for pair in note.arr("clips") {
                        lines.push(format!(
                            "{} 秒 · {}",
                            pair[0],
                            pair[1].as_str().unwrap_or_default()
                        ))
                    }
                    meta["note"] = json!(lines.join("\n\n"));
                }
                Ok(json!({"src":src,"kind":"raw","meta":meta}))
            })();
            match r {
                Ok(v) => rows.push(v),
                Err(e) => issues.push(format!("索引.jsonl 第 {} 行无效（{e}）", index + 1)),
            }
        }
    }
    let dbfile = inside(root, "materials/.clip/data/library.sqlite3")?;
    if dbfile.is_file() {
        let db = Connection::open_with_flags(
            dbfile,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.execute_batch("PRAGMA trusted_schema=OFF;")?;
        let mut statement = db.prepare("SELECT * FROM clips WHERE deleted IS NULL")?;
        let list = statement.query_map([], |r| {
            let mut obj = json!({});
            for (i, k) in r.as_ref().column_names().iter().enumerate() {
                use rusqlite::types::ValueRef::*;
                obj[*k] = match r.get_ref(i)? {
                    Integer(n) => json!(n),
                    Real(n) => json!(n),
                    Text(x) => json!(String::from_utf8_lossy(x)),
                    _ => V::Null,
                };
            }
            Ok(obj)
        })?;
        for item in list {
            let m = item?;
            let rel = PathBuf::from(m.s("cat"))
                .join(m.s("sub"))
                .join(format!("{}.mp4", m.s("name")));
            let src = inside(&root.join("materials"), rel)?;
            rows.push(json!({"src":src,"kind":"clip","meta":m}))
        }
    }
    let mut states = vec![];
    for row in &rows {
        states.push(
            fs::symlink_metadata(row.s("src"))
                .ok()
                .map(|m| (m.len(), m.ino(), m.mtime(), m.mtime_nsec())),
        );
    }
    let signature = sha(serde_json::to_vec(&(&rows, states, &issues))?);
    Ok(json!({"root":root,"signature":signature,"rows":rows,"issues":issues}))
}
fn legacy_origin(row: &V) -> String {
    let m = &row["meta"];
    if row["kind"] == "raw" {
        format!("B站:{}:{}", m.s("bvid"), m.n("page", 1))
    } else {
        format!(
            "旧棠剪:{}:1",
            m["id"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| m["id"].to_string())
        )
    }
}
impl Engine {
    pub fn index_local(&self, rel: &Path, p: &str, c: &Cancel) -> Result<(V, bool)> {
        let file = self.path(rel)?;
        if let Some(a) = self
            .list(
                "SELECT data FROM assets WHERE file=? AND trashed=0",
                [rel.to_string_lossy().as_ref()],
            )?
            .pop()
        {
            self.verified(&a, c)?;
            link(&lock(&self.db), p, a.s("id"))?;
            return Ok((a, true));
        }
        let mut meta = meta_for(rel)?;
        if !meta.s("origin").is_empty()
            && !self
                .list("SELECT data FROM assets WHERE origin=?", [meta.s("origin")])?
                .is_empty()
        {
            meta["origin"] = V::Null;
        }
        let mut a = self.describe(&file, &meta, c)?;
        let missing = self
            .list(
                "SELECT data FROM assets WHERE sha=? AND trashed=0",
                [a.s("sha")],
            )?
            .into_iter()
            .filter(|v| {
                v["kind"] == a["kind"]
                    && self.live(v).is_err()
                    && !self.absolute(v).is_ok_and(|p| p.exists())
                    && (a["bvid"].is_null() || v["bvid"] == a["bvid"] && v["page"] == a["page"])
            })
            .collect::<Vec<_>>();
        let restored = missing.len() == 1;
        if restored {
            let mut old = missing[0].clone();
            old["stamp"] = a["stamp"].clone();
            old.as_object_mut().unwrap().remove("hashMismatch");
            old.as_object_mut().unwrap().remove("missing");
            a = old;
        }
        a["file"] = json!(rel);
        c.check()?;
        self.remember(&a, p)?;
        Ok((a, restored))
    }
    fn scan(&self, job: &V, c: &Cancel) -> Result<V> {
        let _guard = lock(&self.write);
        let assets = self.list("SELECT data FROM assets", [])?;
        let mut files = vec![];
        let mut skip = 0;
        for k in [RAW, CLIP] {
            let walk = walkdir::WalkDir::new(self.path(k)?)
                .follow_links(false)
                .into_iter()
                .filter_entry(|e| !e.file_name().to_string_lossy().starts_with('.'));
            for item in walk {
                c.check()?;
                let Ok(entry) = item else {
                    skip += 1;
                    continue;
                };
                if entry.file_type().is_file() && media_file(entry.path()) {
                    files.push(entry.path().strip_prefix(&self.root)?.to_path_buf())
                }
            }
        }
        let mut indexed = HashSet::new();
        let mut pending = Vec::new();
        let mut by_hash: HashMap<(String, String), Vec<usize>> = HashMap::new();
        for (i, a) in assets.iter().enumerate() {
            c.check()?;
            if i % 20 == 0 {
                self.report(
                    job.s("id"),
                    "核对原片和片段指纹",
                    i as i64 * 58 / assets.len() as i64,
                )?;
            }
            if a.n("trashed", 0) == 0 {
                indexed.insert(PathBuf::from(a.s("file")));
            }
            let path = self.absolute(a)?;
            let data = (|| -> Result<(String, fs::Metadata)> {
                let before = fs::symlink_metadata(&path)?;
                let hash = copy_hash(&path, None, c)?;
                let after = fs::symlink_metadata(&path)?;
                ensure!(
                    before.ino() == after.ino()
                        && before.ctime() == after.ctime()
                        && before.ctime_nsec() == after.ctime_nsec(),
                    "扫描期间文件已变化"
                );
                Ok((hash, after))
            })();
            c.check()?;
            if !data.as_ref().is_ok_and(|(hash, _)| a["sha"] == *hash) && a.n("trashed", 0) == 0 {
                by_hash
                    .entry((a.s("kind").into(), a.s("sha").into()))
                    .or_default()
                    .push(i)
            }
            pending.push(data.ok());
        }
        // Pair the original IDs with verified content, not with whatever now
        // occupies their former names. New paths can complete a chain A→B→Z,
        // and the vacated A may hold an unrelated new import in the same scan.
        files.sort();
        let mut locations = assets
            .iter()
            .map(|a| PathBuf::from(a.s("file")))
            .collect::<Vec<_>>();
        if !by_hash.is_empty() {
            for rel in files.iter().filter(|r| !indexed.contains(*r)) {
                c.check()?;
                let Ok(file) = self.path(rel) else { continue };
                let Ok(before) = fs::symlink_metadata(&file) else {
                    continue;
                };
                let Ok(digest) = copy_hash(&file, None, c) else {
                    continue;
                };
                let Ok(after) = fs::symlink_metadata(&file) else {
                    continue;
                };
                ensure!(
                    before.ino() == after.ino()
                        && before.ctime() == after.ctime()
                        && before.ctime_nsec() == after.ctime_nsec(),
                    "扫描期间新文件已变化"
                );
                locations.push(rel.clone());
                pending.push(Some((digest, after)));
            }
        }
        let mut candidates = vec![];
        for (i, row) in pending.iter().enumerate() {
            let Some((digest, _)) = row else { continue };
            if i < assets.len() && (assets[i].n("trashed", 0) > 0 || assets[i]["sha"] == *digest) {
                continue;
            }
            let meta = meta_for(&locations[i])?;
            let Some(owners) = by_hash.get(&(meta.s("kind").into(), digest.clone())) else {
                continue;
            };
            // Explicit new work and part numbers never borrow another origin's ID.
            // Already catalogued paths can participate in a closed permutation.
            let identified = meta["bvid"].is_string() && i >= assets.len();
            let mut eligible = owners.iter().copied().filter(|&n| {
                !identified
                    || assets[n]["bvid"] == meta["bvid"] && assets[n]["page"] == meta["page"]
            });
            if let Some(owner) = eligible.next() {
                if eligible.next().is_none() {
                    candidates.push((!identified, owner, i));
                }
            }
        }
        candidates.sort_unstable();
        let mut swapped = HashMap::new();
        let mut taken = HashMap::new();
        for (_, owner, i) in candidates {
            if let std::collections::hash_map::Entry::Vacant(slot) = swapped.entry(owner) {
                slot.insert(i);
                taken.insert(i, owner);
            }
        }
        // Do not move any record into a path reserved by another missing record.
        let mut blocked = (0..assets.len())
            .filter(|i| !swapped.contains_key(i))
            .collect::<Vec<_>>();
        while let Some(i) = blocked.pop() {
            if let Some(&owner) = taken.get(&i) {
                if swapped.remove(&owner).is_some() {
                    blocked.push(owner);
                }
            }
        }
        indexed.clear();
        {
            self.verify()?;
            let mut db = lock(&self.db);
            let tx = db.transaction()?;
            for i in swapped.keys() {
                tx.execute(
                    "UPDATE assets SET file=':pending:'||id WHERE id=?",
                    [assets[*i].s("id")],
                )?;
            }
            for (i, a) in assets.iter().enumerate() {
                let at = swapped.get(&i).copied().unwrap_or(i);
                let mut fresh = a.clone();
                fresh["file"] = json!(locations[at]);
                if a.n("trashed", 0) == 0 {
                    indexed.insert(locations[at].clone());
                }
                match &pending[at] {
                    Some((hash, m)) if a["sha"] == *hash => {
                        fresh["stamp"] = json!(stamp(m));
                        fresh["size"] = json!(m.len());
                        fresh.as_object_mut().unwrap().remove("missing");
                        fresh.as_object_mut().unwrap().remove("hashMismatch");
                    }
                    other => {
                        fresh["missing"] = json!(true);
                        fresh["hashMismatch"] = json!(other.is_some());
                    }
                }
                if fresh != *a {
                    store(&tx, &fresh)?;
                }
            }
            c.check()?;
            self.verify()?;
            tx.commit()?;
        }
        let mut added = 0;
        for (i, path) in files.iter().enumerate() {
            c.check()?;
            if indexed.contains(path) {
                continue;
            }
            if i % 16 == 0 {
                self.report(
                    job.s("id"),
                    "索引新素材",
                    58 + i as i64 * 40 / files.len() as i64,
                )?;
            }
            match self.index_local(path, "", c) {
                Ok((_, false)) => added += 1,
                Ok(_) => {}
                Err(_) => skip += 1,
            }
        }
        c.check()?;
        let missing = lock(&self.db).query_row(
            "SELECT count(*) FROM assets WHERE json_extract(data,'$.missing')=1",
            [],
            |r| r.get::<_, i64>(0),
        )?;
        Ok(
            json!({"message":format!("核对 {} 条，新增 {added} 条，跳过 {skip} 条，需要定位 {missing} 条",files.len()),"skipped":skip,"offline":missing,"added":added,"relinked":swapped.len()}),
        )
    }
    pub fn preview_old(&self, a: &V) -> Result<V> {
        let root = if !a.s("root").is_empty() {
            Path::new(a.s("root")).canonicalize()?
        } else {
            self.root.clone()
        };
        let old = read_legacy(&root)?;
        let origins = crate::storage::strings(
            &lock(&self.db),
            "SELECT origin FROM assets WHERE trashed=0 AND origin IS NOT NULL",
            [],
        )?
        .into_iter()
        .collect::<HashSet<_>>();
        let list=old.arr("rows").iter().map(|row|{
   let src=Path::new(row.s("src"));let size=fs::symlink_metadata(src).ok().filter(|m|m.is_file()).map(|m|m.len());
   json!({"source":src,"target":if row["kind"]=="clip"{CLIP}else{RAW},"title":src.file_name().unwrap_or_default().to_string_lossy(),"size":size,
     "state":if size.is_none(){"缺失"}else if origins.contains(&legacy_origin(row)){"待核对版本"}else{"待导入"}})
  }).collect::<Vec<_>>();
        *lock(&self.legacy) = old.clone();
        Ok(json!({"signature":old["signature"],"files":list,"root":root,"issues":old["issues"]}))
    }
    fn backup_index(&self, path: &Path) -> Result<()> {
        mkdir(path.parent().unwrap())?;
        lock(&self.db).execute("VACUUM INTO ?", [path.to_str().context("路径编码错误")?])?;
        let db = Connection::open(path)?;
        ensure!(
            db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? == "ok"
                && !db.prepare("PRAGMA foreign_key_check")?.exists([])?,
            "数据库备份校验失败"
        );
        Ok(())
    }
    fn migrate(&self, j: &V, v: &V, c: &Cancel) -> Result<V> {
        let root = Path::new(v.field("root")?);
        let old = read_legacy(root)?;
        ensure!(old["signature"] == v["signature"], "旧库已变更，请重新预览");
        let backup = self.data.join("backups").join(format!("import-{}", uid()));
        self.backup_index(&backup.join("before.sqlite"))?;
        for (src, name) in [
            ("bilibili-materials/索引.jsonl", "catalog.jsonl"),
            ("materials/.clip/data/library.sqlite3", "clips.sqlite"),
        ] {
            let path = inside(root, src)?;
            if path.is_file() {
                copy_hash(&path, Some(&backup.join(name)), c)?;
            }
        }
        let rows = old.arr("rows");
        let mut issues = vec![];
        let mut created = 0;
        let mut sources: HashMap<String, V> = HashMap::new();
        for (n, row) in rows.iter().enumerate() {
            c.check()?;
            self.report(
                j.s("id"),
                "导入旧版素材",
                n as i64 * 100 / rows.len() as i64,
            )?;
            let src = Path::new(row.s("src"));
            let import = (|| -> Result<()> {
                let m = &row["meta"];
                let mut meta = fields(
                    m,
                    &[
                        "bvid",
                        "page",
                        "url",
                        "author",
                        "published",
                        "views",
                        "likes",
                        "description",
                        "comments",
                        "note",
                    ],
                );
                meta["kind"] = row["kind"].clone();
                meta["origin"] = json!(legacy_origin(row));
                meta["allocate"] = json!(true);
                if row["kind"] == "raw" {
                    merge(
                        &mut meta,
                        json!({"site":"B站","topic":m.name("topic","旧素材"),"title":m.name("title",&src.file_stem().unwrap_or_default().to_string_lossy())}),
                    );
                } else {
                    merge(
                        &mut meta,
                        json!({"topic":m.name("cat","旧素材"),"sub":m.s("sub"),"title":m.name("name","旧片段")}),
                    );
                    if let Some(a) = sources.get(m.s("source")) {
                        let path = Path::new(m.s("source"));
                        let stat = fs::symlink_metadata(path)?;
                        let version = sha(format!(
                            "{}:{}:{}",
                            m.s("source"),
                            stat.len(),
                            stat.mtime() as i128 * 1000000000 + stat.mtime_nsec() as i128
                        ));
                        let cfg = serde_json::from_str::<V>(m.s("cleanup")).unwrap_or_default();
                        let mode = cfg.name("mode", "original");
                        if (m.s("version").is_empty() || m.s("version") == &version[..32])
                            && copy_hash(path, None, c)? == a.s("sha")
                            && m["start"].is_i64()
                            && m["end"].is_i64()
                            && crate::media::selection(m, a.n("duration", 0)).is_ok()
                            && crate::media::filter(a, &cfg, mode).is_ok()
                        {
                            meta["clip"] = json!({"source":a["id"],"sourceHash":a["sha"],"start":m["start"],"end":m["end"],"mode":mode,"boxes":cfg.arr("boxes")});
                        }
                    }
                }
                let stage = Stage::new(&self.path(base(row.s("kind"))?)?)?;
                let tmp = stage.0.join(format!("original.{}", ext(src)));
                ensure!(
                    copy_hash(src, Some(&tmp), c)? == copy_hash(&tmp, None, c)?,
                    "旧版副本校验失败"
                );
                let r = self.publish_media(&tmp, &meta, "", false, c)?;
                if r["state"] != "existing" {
                    created += 1
                }
                sources.insert(row.s("src").into(), self.asset(r.s("asset"))?);
                Ok(())
            })();
            if let Err(e) = import {
                issues.push(format!(
                    "{} · {e}",
                    src.file_name().unwrap_or_default().to_string_lossy()
                ));
            }
        }
        c.check()?;
        Ok(
            json!({"message":format!("迁移新增 {created} 条，跳过 {} 条",issues.len()),"skipped":issues.len(),"issues":issues.into_iter().take(12).collect::<Vec<_>>(),"path":backup}),
        )
    }
    fn backup(&self, job: &V, input: &V, c: &Cancel) -> Result<V> {
        let parent = self.checked_destination(input)?;
        ensure!(!parent.starts_with(&self.root), "备份位置应在工作区外部");
        let scan = self.scan(job, c)?;
        ensure!(
            scan.n("offline", 0) == 0 && scan.n("skipped", 0) == 0,
            "有素材缺失或无法读取，已停止备份"
        );
        let _guard = lock(&self.write);
        let _film = lock(&self.edit);
        self.check_films()?;
        let assets = self.list("SELECT data FROM assets", [])?;
        let exports = input["includeExports"] != false;
        let mut checks = Vec::new();
        let mut expected = HashMap::new();
        if exports {
            for entry in self.list(
                "SELECT data FROM production_artifacts WHERE ready=1 AND kind='export'",
                [],
            )? {
                let v = &entry["artifact"];
                if !v["relative"].is_string() {
                    continue;
                }
                expected.insert(v.field("relative")?.to_owned(), v.field("hash")?.to_owned());
                if let (Some(rel), Some(bytes)) =
                    (v["manifest"].as_str(), entry["manifest"].as_str())
                {
                    expected.insert(rel.to_owned(), sha(bytes));
                }
            }
        }
        let required = assets.iter().map(|a| a.n("size", 0) as u64).sum::<u64>()
            + dir_size(&self.path("projects")?)
            + fs::metadata(self.data.join("index.sqlite"))?.len()
            + 1048576
            + if exports {
                dir_size(&self.path("exports")?)
            } else {
                0
            };
        ensure!(free(&parent) > required, "备份空间不足");
        let tmp = Stage::new(&parent)?;
        for name in [RAW, CLIP, DATA, "projects"] {
            mkdir(&tmp.0.join(name))?;
        }
        let path = tmp.0.join(DATA).join("index.sqlite");
        self.backup_index(&path)?;
        {
            let db = Connection::open(&path)?;
            db.execute_batch("DELETE FROM production_artifacts;DELETE FROM productions;DELETE FROM jobs;DELETE FROM operations;DELETE FROM cached_steps;DELETE FROM conversations;DELETE FROM native_state;DELETE FROM asset_changes;VACUUM;")?;
            db.execute("UPDATE info SET value=? WHERE key='id'", [uid()])?;
            for (pos, a) in assets.iter().enumerate() {
                self.report(
                    job.s("id"),
                    "校验并备份媒体",
                    pos as i64 * 95 / assets.len() as i64,
                )?;
                let src = self.live(a)?;
                let dest = inside(&tmp.0, src.strip_prefix(&self.root)?)?;
                mkdir(dest.parent().unwrap())?;
                ensure!(
                    copy_hash(&src, Some(&dest), c)? == a.s("sha"),
                    "备份素材内容有变"
                );
                if pos == 0 {
                    hold_at("backup", c)?;
                }
                ensure!(copy_hash(&dest, None, c)? == a.s("sha"), "备份素材副本有变");
                self.live(a)?;
                checks.push(json!({"file":src.strip_prefix(&self.root)?,"sha256":a["sha"]}));
                let mut copy = a.clone();
                copy["stamp"] = json!(stamp(&fs::metadata(dest)?));
                store(&db, &copy)?;
            }
            for name in if exports {
                vec!["projects", "exports"]
            } else {
                vec!["projects"]
            } {
                for e in walkdir::WalkDir::new(self.path(name)?).follow_links(false) {
                    let item = e?;
                    let rel = item.path().strip_prefix(&self.root)?;
                    let dest = inside(&tmp.0, rel)?;
                    if item.file_type().is_dir() {
                        mkdir(&dest)?;
                        continue;
                    }
                    ensure!(
                        item.file_type().is_file(),
                        "{} 含链接或特殊文件，无法备份",
                        rel.display()
                    );
                    let hash = copy_hash(item.path(), Some(&dest), c)?;
                    ensure!(
                        hash == copy_hash(&dest, None, c)?
                            && hash == copy_hash(item.path(), None, c)?,
                        "文件副本不一致"
                    );
                    if let Some(reference) =
                        expected.remove(rel.to_str().context("文件名编码无效")?)
                    {
                        ensure!(
                            hash == reference,
                            "已核验的成片或来源表发生变化，不能发布不完整备份"
                        );
                    }
                    checks.push(json!({"file":rel,"sha256":hash}));
                }
            }
            ensure!(
                expected.is_empty(),
                "已登记的成片或来源表已移走，请恢复文件或选择不含成片的备份"
            );
            self.check_films()?;
            ensure!(
                db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))? == "ok"
                    && !db.prepare("PRAGMA foreign_key_check")?.exists([])?,
                "备份完整性检查失败"
            );
        }
        c.check()?;
        self.verify()?;
        ensure!(self.checked_destination(input)? == parent, "备份位置已变化");
        save(
            &tmp.0.join(DATA).join("backup-checksums.json"),
            &json!({"schema":1,"created":now(),"includeExports":exports,"files":checks}),
        )?;
        let out = parent.join(format!("棠剪备份-{}-{}", now(), &uid()[..8]));
        c.check()?;
        publish_folder(&tmp.0, &out)?;
        Ok(
            json!({"path":out,"includeExports":exports,"files":checks.len(),"message":if exports{"素材、工程、历史、成片与索引已校验并备份"}else{"素材、工程、历史与索引已备份，未包含成片"}}),
        )
    }
    fn pack(&self, input: &V, c: &Cancel) -> Result<V> {
        let parent = self.checked_destination(input)?;
        let film = &input["film"];
        crate::studio::validate(film)?;
        let tmp = Stage::new(&parent)?;
        mkdir(&tmp.0.join("media"))?;
        let mut entries = vec![];
        let mut seen = HashSet::new();
        for item in film.arr("items") {
            if item.s("asset").is_empty() {
                continue;
            }
            let k = id(item.s("asset"))?;
            let a = self.asset(k)?;
            crate::studio::validate_source(item, &a)?;
            if !seen.insert(k) {
                continue;
            }
            let file = self.live(&a)?;
            let rel = format!("media/{k}.{}", ext(&file));
            let dst = inside(&tmp.0, &rel)?;
            ensure!(
                copy_hash(&file, Some(&dst), c)? == a.s("sha")
                    && copy_hash(&dst, None, c)? == a.s("sha"),
                "素材校验失败"
            );
            let mut row = fields(&a, &["id", "sha", "title", "kind"]);
            row["file"] = json!(rel);
            entries.push(row)
        }
        save(
            &tmp.0.join("film.json"),
            &json!({"film":film,"files":entries}),
        )?;
        c.check()?;
        ensure!(self.checked_destination(input)? == parent, "打包目录已变化");
        let out = parent.join(format!(
            "{} · {}.tangproject",
            filename(film.s("name")),
            &uid()[..8]
        ));
        c.check()?;
        publish_folder(&tmp.0, &out)?;
        Ok(json!({"path":out,"message":"工程和引用素材已完成打包"}))
    }
    fn unpack(&self, input: &V, c: &Cancel) -> Result<V> {
        let dir = Path::new(input.field("folder")?).canonicalize()?;
        let data = read_json(&inside(&dir, "film.json")?)?;
        let mut film = data["film"].clone();
        crate::studio::validate(&film)?;
        let mut required = film
            .arr("items")
            .iter()
            .filter_map(|i| i["asset"].as_str())
            .collect::<HashSet<_>>();
        let mut selected = vec![];
        for row in data.arr("files") {
            let k = id(row.s("id"))?;
            let rel = Path::new(row.field("file")?);
            ensure!(
                required.remove(k)
                    && media_file(rel)
                    && rel.parent() == Some(Path::new("media"))
                    && rel.file_stem() == Some(k.as_ref()),
                "工程包媒体路径无效"
            );
            let src = inside(&dir, rel)?;
            ensure!(
                copy_hash(&src, None, c)? == row.s("sha")
                    && film
                        .arr("items")
                        .iter()
                        .all(|i| i["asset"] != k || i["sha"] == row["sha"]),
                "工程包素材校验失败"
            );
            selected.push((row, src))
        }
        ensure!(required.is_empty(), "工程包文件清单不完整");
        let mut created = vec![];
        let mut mapping = HashMap::new();
        let outcome = (|| -> Result<V> {
            for (row, src) in selected {
                let kind = row.name("kind", "raw");
                let prior = self
                    .list(
                        "SELECT data FROM assets WHERE sha=? AND trashed=0",
                        [row.s("sha")],
                    )?
                    .into_iter()
                    .find(|a| a["kind"] == kind && self.live(a).is_ok());
                let k = if let Some(asset) = prior {
                    self.verified(&asset, c)?;
                    asset.s("id").to_string()
                } else {
                    let stage = Stage::new(&self.path(base(kind)?)?)?;
                    let copy = stage.0.join(format!("media.{}", ext(&src)));
                    ensure!(
                        copy_hash(&src, Some(&copy), c)? == row.s("sha"),
                        "导入过程中素材有变化"
                    );
                    let r=self.publish_media(&copy,&json!({"title":row.name("title","工程素材"),"kind":kind,"topic":"工程导入","allocate":true}),"",false,c)?;
                    let k = r.s("asset").to_string();
                    created.push(k.clone());
                    k
                };
                mapping.insert(row.s("id"), k);
            }
            for item in film["items"].as_array_mut().unwrap() {
                if let Some(k) = mapping.get(item.s("asset")) {
                    item["asset"] = json!(k)
                }
            }
            film["name"] = json!(format!("{} · 导入", filename(film.s("name"))));
            c.check()?;
            let fresh = self.create_film(&film)?;
            Ok(json!({"film":fresh["id"],"name":fresh["name"],"message":"已生成独立的可编辑工程"}))
        })();
        if outcome.is_err() {
            for k in &created {
                // An outbox failure may occur after the film's durable commit.
                if self.ensure_unreferenced(k).is_err() {
                    continue;
                }
                if let Ok(a) = self.asset(k) {
                    if let Ok(f) = self.verified(&a, &Cancel::new()) {
                        if lock(&self.db)
                            .execute("DELETE FROM assets WHERE id=?", [k])
                            .is_ok()
                        {
                            let _ = fs::remove_file(f);
                        }
                    }
                }
            }
        }
        outcome
    }
    pub fn maintenance(&self, j: &V, input: &V, c: &Cancel) -> Result<V> {
        match j.s("kind") {
            "scan" => self.scan(j, c),
            "backup" => self.backup(j, input, c),
            "migration" => self.migrate(j, input, c),
            "pack" => self.pack(input, c),
            "unpack" => self.unpack(input, c),
            _ => bail!("未知维护操作"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_json_accepts_commented_assignments() {
        let text = "\u{feff}// 作品=编号\r\n/* 旧库 */\n// 第二行\nconst extras = {\"text\":\"a=b // 原样保留\"};\n";
        assert_eq!(
            legacy_assignment(text, "extras"),
            Some(json!({"text":"a=b // 原样保留"}))
        );
        assert_eq!(
            legacy_assignment("const catalog=[];", "catalog"),
            Some(json!([]))
        );
    }

    #[test]
    fn legacy_json_rejects_expressions_and_incorrect_shapes() {
        for invalid in [
            "// const extras = {};",
            "/* const extras = {};",
            "const extras = readNotes();",
            "const extras = {}; readNotes();",
            "const extras = [];",
            "const other = {};",
        ] {
            assert!(legacy_assignment(invalid, "extras").is_none(), "{invalid}");
        }
    }
}
