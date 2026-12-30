//! Formats 2 and 3 are opened only in a private staging directory. No SQLite access
//! at all (even a read-only WAL connection may create side files) on source.
use crate::{catalog, common::*, storage, studio};
use rusqlite::Connection;
use std::{collections::BTreeMap, os::unix::fs::MetadataExt};

pub fn archive_tasks(db: &Connection) -> Result<()> {
    // Never allow retry to replay legacy paths or permissions. The index backup
    // retains the original unmodified request, including the historical approval.
    db.execute_batch("UPDATE jobs SET input='{}',data=json_set(data,'$.archivedSource',json('true'),
 '$.state',CASE WHEN json_extract(data,'$.state') IN ('running','queued','interrupted') THEN 'cancelled' ELSE json_extract(data,'$.state') END,
 '$.stage','旧版记录 · 不会重试');
 UPDATE productions SET session=NULL,state=CASE WHEN state='done' THEN 'done' ELSE 'cancelled' END;
 UPDATE productions SET data=json_set(json_remove(data,'$.approved','$.approval','$.authority','$.session'),
 '$.archivedSource',json('true'),'$.state',state,'$.stage','旧版记录 · 旧授权已失效'),
 summary=json_set(json_remove(summary,'$.approved','$.approval','$.session'),'$.archivedSource',json('true'),
 '$.state',state,'$.stage','旧版记录 · 旧授权已失效');")?;
    Ok(())
}
fn idle(source: &Path) -> Result<()> {
    for name in ["owner.json", "index.sqlite-wal", "index.sqlite-journal"] {
        let p = inside(source, format!("{DATA}/{name}"))?;
        ensure!(
            !p.try_exists()? || name != "owner.json" && open_regular(&p)?.metadata()?.len() == 0,
            "旧版仍在运行或含未合并的事务，请先在旧版打开并正常关闭工作区"
        );
    }
    Ok(())
}
type Signature = (u64, u64, u64, i64, i64);
type Entries = BTreeMap<PathBuf, Option<Signature>>;
fn inventory(source: &Path) -> Result<Entries> {
    idle(source)?;
    let mut rows = BTreeMap::new();
    for name in [DATA, RAW, CLIP, "projects", "exports"] {
        let path = inside(source, name)?;
        if matches!(name, "projects" | "exports") && !path.try_exists()? {
            continue;
        }
        ensure!(path.is_dir(), "旧库缺少 {name}");
        let tree = walkdir::WalkDir::new(&path)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                !(name == DATA
                    && e.depth() == 1
                    && matches!(
                        e.file_name().to_str(),
                        Some(
                            "cache"
                                | "owner.json"
                                | "engine.lock"
                                | "index.sqlite-wal"
                                | "index.sqlite-shm"
                                | "index.sqlite-journal"
                        )
                    ))
            });
        for entry in tree {
            let e = entry?;
            let rel = e.path().strip_prefix(source)?;
            let m = fs::symlink_metadata(e.path())?;
            ensure!(
                m.is_file() || m.is_dir(),
                "旧目录含链接或特殊文件 · {}",
                rel.display()
            );
            ensure!(rel.to_str().is_some(), "文件名无法转为 UTF-8");
            rows.insert(
                rel.to_owned(),
                m.is_file()
                    .then_some((m.len(), m.dev(), m.ino(), m.ctime(), m.ctime_nsec())),
            );
        }
    }
    ensure!(
        rows.get(Path::new(".tang-workspace/index.sqlite"))
            .is_some_and(Option::is_some),
        "未找到旧索引"
    );
    Ok(rows)
}
fn copy_all(source: &Path, dst: &Path, files: &Entries) -> Result<u64> {
    let bytes = files
        .values()
        .flatten()
        .try_fold(0u64, |s, m| s.checked_add(m.0))
        .context("文件总量异常")?;
    let index = fs::metadata(inside(source, format!("{DATA}/index.sqlite"))?)?.len();
    ensure!(
        free(dst)
            > bytes
                .saturating_add(index.saturating_mul(3))
                .saturating_add(64 * 1024 * 1024),
        "目标盘空间不足"
    );
    let c = Cancel::new();
    for (rel, sig) in files {
        let to = inside(dst, rel)?;
        if sig.is_none() {
            mkdir(&to)?;
            continue;
        }
        let digest = copy_hash(&inside(source, rel)?, Some(&to), &c)?;
        ensure!(
            hash_file(&to)? == digest,
            "副本文件校验失败 · {}",
            rel.display()
        );
    }
    for (rel, _) in files.iter().rev().filter(|(_, v)| v.is_none()) {
        sync_dir(&inside(dst, rel)?)?;
    }
    Ok(bytes)
}
fn unknown(issues: &mut Vec<String>, key: &str, record: &V, allow: &str) {
    if let Some(o) = record.as_object() {
        for k in o
            .keys()
            .filter(|k| !allow.split_whitespace().any(|f| f == k.as_str()))
        {
            issues.push(format!("{key} 保留未识别字段 · {k}"));
        }
    }
}
fn archive_chat(e: &Engine, workspace: &str, issues: &mut Vec<String>) -> Result<usize> {
    let base = tang_protocol::user_data();
    let root = inside(&base, format!("pi/sessions/{}", id(workspace)?))?;
    if !root.try_exists()? {
        return Ok(0);
    }
    let mut count = 0;
    for row in fs::read_dir(&root)? {
        let entry = row?;
        let path = entry.path();
        if ext(&path) != "json" {
            continue;
        }
        let Some(k) = path
            .file_stem()
            .and_then(|v| v.to_str())
            .filter(|v| valid_id(v))
        else {
            continue;
        };
        let archived = (|| -> Result<V> {
            let chat = read_json(&path)?;
            let info = &chat["info"];
            ensure!(
                info["id"] == k
                    && info["workspace"] == workspace
                    && info.n("updated", 0) > 0
                    && chat["messages"].is_array(),
                "会话与工作区不匹配"
            );
            let title = info.field("title")?.chars().take(96).collect::<String>();
            let mut messages = vec![];
            for m in chat.arr("messages") {
                ensure!(
                    matches!(m.s("role"), "assistant" | "user" | "tool" | "error")
                        && m["text"].is_string(),
                    "会话内容损坏"
                );
                let mut text = m.s("text").to_string();
                for v in m.arr("results") {
                    text.push_str(&format!(
                        "\n{} · {} P{}",
                        v.s("title"),
                        v.s("bvid"),
                        v.n("page", 1)
                    ));
                }
                messages.push(json!({"role":m["role"],"text":text}));
            }
            let out = json!({"info":{"id":k,"workspace":e.key,"updated":info["updated"],"title":format!("旧版 · {title}"),"profile":"","model":"只读","archivedSource":true},"messages":messages});
            ensure!(out.to_string().len() < 12 * 1024 * 1024, "会话过长");
            Ok(out)
        })();
        match archived {
            Ok(t) => {
                let info = &t["info"];
                lock(&e.db).execute(
                    "INSERT INTO conversations VALUES(?,?,?,?)",
                    params![k, info.n("updated", 0), info.s("title"), t.to_string()],
                )?;
                count += 1;
            }
            Err(err) => issues.push(format!("会话 {k} 保留在原目录 · {err}")),
        }
    }
    Ok(count)
}
fn inspect(e: &Engine, from: u32, chat: bool) -> Result<V> {
    let mut issues = vec![];
    let previous: String = lock(&e.db).query_row(
        "SELECT value FROM info WHERE key='previousWorkspace'",
        [],
        |r| r.get(0),
    )?;
    id(&previous)?;
    ensure!(previous != e.key, "副本身份错误");
    let mut hashes = BTreeMap::new();
    let asset_ids = storage::strings(&lock(&e.db), "SELECT id FROM assets", [])?;
    for k in &asset_ids {
        let mut a = e
            .any_asset(k)
            .with_context(|| format!("素材记录损坏 · {k}"))?;
        unknown(&mut issues,k,&a,"id kind file title topic sub size created stamp favorite sha origin site url page bvid published author views likes comments note description clip missing trashed hashMismatch duration width height audio codec fps");
        let path = e.absolute(&a)?;
        let meta = open_regular(&path)
            .with_context(|| format!("旧库缺少素材 {k}，请先重新定位"))?
            .metadata()?;
        ensure!(
            a["id"] == *k
                && meta.len() == a.n("size", -1) as u64
                && hash_file(&path)? == a.s("sha"),
            "旧库素材指纹不符 · {k}"
        );
        let ok:bool=lock(&e.db).query_row("SELECT EXISTS(SELECT 1 FROM assets WHERE id=? AND file=? AND sha=? AND trashed=? AND origin IS ?)",params![k,a.s("file"),a.s("sha"),a.n("trashed",0),a["origin"].as_str().filter(|s|!s.is_empty())],|r|r.get(0))?;
        ensure!(ok, "素材编号、来源或路径索引不一致 · {k}");
        a["stamp"] = json!(catalog::stamp(&meta));
        hashes.insert(k.clone(), a.s("sha").to_string());
        catalog::store(&lock(&e.db), &a)?;
    }
    let mut stats = json!({});
    let mut count_text = 0;
    let mut count_media = 0;
    for row in e.list(
        "SELECT json_object('film',id,'revision',revision) FROM film_catalog",
        [],
    )? {
        let k = row.s("film");
        let current = e.film(k).with_context(|| format!("工程或历史损坏 · {k}"))?;
        ensure!(current["revision"] == row["revision"], "工程版本不符 · {k}");
        unknown(&mut issues,k,&current,"schema id name revision updated created width height fps background tracks items markers note");
        for i in current.arr("items") {
            unknown(&mut issues,i.s("id"),i,"x y scale angle opacity gain id track kind asset sha name start length offset speed endSpeed reverse freeze silent duck fadeIn fadeOut fadeInAt fadeOutAt introAt outroAt fit flipX flipY backdrop crop grade mask keys intro introMs outro outroMs text style group");
            if i["kind"] == "text" {
                count_text += 1;
                continue;
            }
            let a = e
                .any_asset(i.s("asset"))
                .with_context(|| format!("工程 {k} 缺少素材 {}", i.s("asset")))?;
            studio::validate_source(i, &a).with_context(|| format!("工程 {k} 有失效片段"))?;
            count_media += 1;
        }
    }
    let mut subtitles = 0;
    let insight_assets = storage::strings(&lock(&e.db), "SELECT asset FROM insights", [])?;
    for k in insight_assets {
        let v = e.one("SELECT data FROM insights WHERE asset=?", [&k])?;
        ensure!(
            v["asset"] == k && v["subtitles"].is_array(),
            "字幕记录无效 · {k}"
        );
        for sub in v.arr("subtitles") {
            ensure!(
                sub.f("start", -1.) >= 0.
                    && sub.f("end", 0.) > sub.f("start", 0.)
                    && sub["text"].is_string(),
                "旧版字幕时间或文本错误 · {k}"
            );
            subtitles += 1;
        }
    }
    let (mut exports, mut previews) = (0, 0);
    for r in e.list("SELECT data FROM production_artifacts WHERE ready=1", [])? {
        let a = &r["artifact"];
        let path = e.output_path(a, false)?;
        ensure!(
            hash_file(&path).with_context(|| format!("交付文件缺失 · {}", a.s("relative")))?
                == a.s("hash")
                && fs::metadata(&path)?.len() == a.n("bytes", 0) as u64,
            "旧版交付指纹不一致 · {}",
            a.s("id")
        );
        if a["kind"] == "export" {
            let manifest = e.output_path(a, true)?;
            let m = read_json(&manifest)?;
            ensure!(
                m["sha256"] == a["hash"]
                    && m["film"] == a["film"]
                    && m["revision"] == a["revision"]
                    && hash_file(&manifest)? == sha(r.field("manifest")?),
                "成片来源表已变化 · {}",
                a.s("id")
            );
            for clip in m.arr("clips") {
                let src = &clip["source"];
                if hashes
                    .get(src.s("asset"))
                    .is_none_or(|h| h != src.s("sha256"))
                {
                    issues.push(format!(
                        "旧成片 {} 的来源 {} 已不在素材库",
                        a.s("id"),
                        src.s("asset")
                    ));
                }
            }
            exports += 1;
        } else {
            previews += 1;
        }
    }
    let chats = if chat {
        archive_chat(e, &previous, &mut issues)?
    } else {
        0
    };
    let db = lock(&e.db);
    for (key, table) in [
        ("assets", "assets"),
        ("projects", "projects"),
        ("films", "film_catalog"),
        ("versions", "film_versions"),
        ("jobs", "jobs"),
        ("productions", "productions"),
        ("shots", "shots"),
        ("pendingReceipts", "production_artifacts WHERE ready=0"),
    ] {
        let n: i64 = db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?;
        stats[key] = json!(n);
    }
    if stats.n("pendingReceipts", 0) > 0 {
        issues.push("旧版有未完成的交付凭据，已保留记录并停止自动交付".into());
    }
    ensure!(
        db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))? == "ok"
            && !db.prepare("PRAGMA foreign_key_check")?.exists([])?,
        "新版索引完整性错误"
    );
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?;
    merge(
        &mut stats,
        json!({"textItems":count_text,"mediaItems":count_media,"subtitles":subtitles,"exports":exports,"previews":previews,"chats":chats}),
    );
    Ok(
        json!({"sourceWorkspace":previous,"workspace":e.key,"from":from,"to":4,"created":now(),"stats":stats,"issues":issues,"archivedTasks":true,"importedChatText":chat}),
    )
}
pub fn run(source: &Path, folder: &Path, chat: bool) -> Result<V> {
    let src = source.canonicalize()?;
    let dst = folder.canonicalize()?;
    ensure!(
        src.parent().is_some() && dst.is_dir() && !dst.starts_with(&src),
        "请另选旧工作区以外的已有目录"
    );
    let original = inventory(&src)?;
    let index = inside(&src, format!("{DATA}/index.sqlite"))?;
    let from = tang_protocol::workspace_header(&open_regular(&index)?)?;
    ensure!(from != 4, "此工作区已是格式 4，请直接打开，无需再次导入");
    ensure!(
        matches!(from, 2 | 3),
        "检测到格式 {from}，仅能导入格式 2、3 的旧版工作区"
    );
    let stage = Stage::new(&dst)?;
    let bytes = copy_all(&src, &stage.0, &original)?;
    let mut report = {
        let engine = Engine::open(&stage.0, false, None, Some(from))?;
        inspect(&engine, from, chat)?
    };
    let check = Engine::open(&stage.0, false, report["workspace"].as_str(), None)?;
    ensure!(
        check.agent.state().n("damaged", 0) == 0,
        "导入的会话记录不可读"
    );
    drop(check);
    ensure!(
        inventory(&src)? == original,
        "复制期间原目录变化，请关闭旧版后重试"
    );
    let path = dst.join(format!("棠剪工作区-{}-{}", now(), &uid()[..8]));
    let target = path.join(DATA).join("upgrade-report.json");
    let files = original.values().flatten().count();
    let warnings = report.arr("issues").len();
    merge(
        &mut report,
        json!({"path":path,"report":target,"files":files,"bytes":bytes,"warnings":warnings}),
    );
    let stage_report = inside(&stage.0, format!("{DATA}/upgrade-report.json"))?;
    ensure!(
        !stage_report.try_exists()?,
        "旧库已有同名导入报告，请先核对"
    );
    save(&stage_report, &report)?;
    publish_folder(&stage.0, &path)?;
    Ok(fields(
        &report,
        &[
            "sourceWorkspace",
            "workspace",
            "from",
            "to",
            "path",
            "report",
            "stats",
            "bytes",
            "files",
            "warnings",
        ],
    ))
}
