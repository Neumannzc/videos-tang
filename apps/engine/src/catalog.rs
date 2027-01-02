use crate::common::*;
use rusqlite::Connection;
use std::{collections::HashSet, os::unix::fs::MetadataExt};

pub fn stamp(m: &fs::Metadata) -> f64 {
    m.mtime() as f64 * 1000. + m.mtime_nsec() as f64 / 1e6
}
pub fn date(ms: i64) -> String {
    let time: libc::time_t = ms / 1000;
    let mut t = unsafe { std::mem::zeroed::<libc::tm>() };
    unsafe {
        libc::localtime_r(&time, &mut t);
    }
    format!("{}-{:02}-{:02}", t.tm_year + 1900, t.tm_mon + 1, t.tm_mday)
}
pub fn component(s: &str, len: usize) -> Result<&str> {
    let s = text(s, len)?;
    ensure!(
        !s.contains(['\\', '/']) && !s.starts_with('.') && !s.ends_with('.'),
        "名称中不能有路径分隔符或隐藏文件前缀"
    );
    Ok(s)
}
pub fn base(kind: &str) -> Result<&'static str> {
    match kind {
        "raw" => Ok(RAW),
        "clip" => Ok(CLIP),
        _ => bail!("素材类型无效"),
    }
}
fn clear(a: &mut V, k: &str) {
    if let Some(o) = a.as_object_mut() {
        o.remove(k);
    }
}
pub fn store(db: &Connection, a: &V) -> Result<()> {
    let key = id(a.s("id"))?;
    ensure!(
        a.s("sha").len() == 64 && a.s("sha").bytes().all(|v| v.is_ascii_hexdigit()),
        "素材校验码无效"
    );
    db.execute("INSERT INTO assets(id,file,origin,sha,created,trashed,data) VALUES(?,?,?,?,?,?,?)
 ON CONFLICT(id) DO UPDATE SET file=excluded.file,origin=excluded.origin,sha=excluded.sha,trashed=excluded.trashed,data=excluded.data",
  params![key,a.field("file")?,a["origin"].as_str().filter(|s|!s.is_empty()),a.s("sha"),a.n("created",0),a.n("trashed",0),a.to_string()])?;
    Ok(())
}
pub fn link(db: &Connection, p: &str, k: &str) -> Result<()> {
    if !p.is_empty() {
        db.execute(
            "INSERT OR IGNORE INTO uses VALUES(?,?)",
            params![id(p)?, id(k)?],
        )
        .context("项目不存在")?;
    }
    Ok(())
}
pub fn display_meta(a: &V) -> V {
    fields(
        a,
        &[
            "id", "title", "topic", "kind", "duration", "width", "height", "audio", "bvid", "page",
            "url", "author",
        ],
    )
}
fn original_prefix(site: &str, key: &str, page: i64) -> String {
    if site == "B站" {
        format!("{}_p{page}", filename(key))
    } else {
        format!("{}_{}", filename(site), filename(key))
    }
}
// Iterate in a stable order and apply paging after all eligibility checks.
// The order index avoids building a temporary sort of complete JSON rows.
fn select_assets(
    db: &Connection,
    spec: &V,
    mut offset: usize,
    limit: usize,
    eligible: impl Fn(&V) -> bool,
) -> Result<Vec<V>> {
    let project = spec.s("project");
    let kind = spec.s("kind");
    let word = spec.s("keyword").to_lowercase();
    ensure!(
        matches!(kind, "" | "raw" | "clip") && word.chars().count() <= 240,
        "检索条件无效"
    );
    let mut sql = String::from("SELECT a.data FROM assets a WHERE a.trashed=0");
    let mut args = vec![];
    if !project.is_empty() {
        args.push(id(project)?.to_owned());
        sql.push_str(" AND EXISTS(SELECT 1 FROM uses u WHERE u.project=? AND u.asset=a.id)");
    }
    if let Some(ids) = spec.get("ids").filter(|x| !x.is_null()) {
        ensure!(ids.is_array(), "请使用素材编号列表");
        if spec.arr("ids").is_empty() {
            return Ok(vec![]);
        }
        // Pass values as data. This also keeps oversized ID lists away from
        // SQLite's variable limit and lets small lists use the primary key.
        args.push(ids.to_string());
        sql.push_str(" AND a.id IN (SELECT value FROM json_each(?) WHERE type='text')");
    }
    if limit == 0 {
        return Ok(vec![]);
    }
    sql.push_str(" ORDER BY a.created DESC,a.rowid DESC");
    let mut st = db.prepare(&sql)?;
    let mut rows = st.query(rusqlite::params_from_iter(args))?;
    let mut selected = Vec::new();
    while let Some(row) = rows.next()? {
        let a = parse(row.get(0)?)?;
        if a.b("missing") || a.b("hashMismatch") || (!kind.is_empty() && a["kind"] != kind) {
            continue;
        }
        // SQLite's default lower() does not handle Unicode case folding.
        if !word.is_empty()
            && ![
                "title",
                "site",
                "topic",
                "sub",
                "author",
                "note",
                "bvid",
                "description",
            ]
            .iter()
            .any(|f| a.s(f).to_lowercase().contains(&word))
        {
            continue;
        }
        if !eligible(&a) {
            continue;
        }
        if offset > 0 {
            offset -= 1;
            continue;
        }
        selected.push(a);
        if selected.len() == limit {
            break;
        }
    }
    Ok(selected)
}

impl Engine {
    pub fn asset(&self, k: &str) -> Result<V> {
        let a = self.any_asset(k)?;
        ensure!(a.n("trashed", 0) == 0, "素材已移至回收站");
        Ok(a)
    }
    pub fn any_asset(&self, k: &str) -> Result<V> {
        self.one("SELECT data FROM assets WHERE id=?", [id(k)?])
    }
    pub fn absolute(&self, a: &V) -> Result<PathBuf> {
        let path = Path::new(a.field("file")?);
        ensure!(
            media_file(path) && path.starts_with(base(a.s("kind"))?),
            "素材路径无效"
        );
        if a.n("trashed", 0) > 0 {
            let suffix = path.extension().unwrap_or_default().to_string_lossy();
            self.path(format!("{DATA}/trash/{}.{suffix}", id(a.s("id"))?))
        } else {
            self.path(path)
        }
    }
    pub fn live(&self, a: &V) -> Result<PathBuf> {
        ensure!(!a.b("hashMismatch"), "文件内容已改变，请重新定位原始素材");
        let file = self.absolute(a)?;
        let m = fs::symlink_metadata(&file).context("素材文件缺失，请重新定位")?;
        ensure!(
            m.is_file()
                && m.len() == a.n("size", 0) as u64
                && (stamp(&m) - a.f("stamp", 0.)).abs() < 1.0,
            "素材文件已变化，请扫描或重连"
        );
        Ok(file)
    }
    pub fn verified(&self, a: &V, c: &Cancel) -> Result<PathBuf> {
        let file = self.live(a)?;
        ensure!(
            copy_hash(&file, None, c)? == a.s("sha"),
            "素材内容与索引不一致，请扫描并重新定位"
        );
        ensure!(self.live(a)? == file, "核验时素材已移动");
        Ok(file)
    }
    pub fn matching(&self, spec: &V) -> Result<Vec<V>> {
        self.verify()?;
        select_assets(&lock(&self.db), spec, 0, usize::MAX, |_| true)
    }

    // A read-only WAL snapshot keeps disk checks outside the writer mutex.
    // In particular a slow or missing source cannot hold up another client.
    pub fn available_assets(
        &self,
        spec: &V,
        video: bool,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<V>> {
        use rusqlite::OpenFlags;
        let db = Connection::open_with_flags(
            self.path(format!("{DATA}/index.sqlite"))?,
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.execute_batch("PRAGMA trusted_schema=OFF;")?;
        let selected = select_assets(&db, spec, offset, limit, |a| {
            (!video || a.n("width", 0) > 0) && self.live(a).is_ok()
        })?;
        self.verify()?;
        Ok(selected)
    }
    pub fn check_files(&self) -> Result<()> {
        if self.jobs.maintenance() {
            return Ok(());
        }
        let Ok(_guard) = self.write.try_lock() else {
            return Ok(());
        };
        let pos = self.scan_pos.load(Ordering::Relaxed) as i64;
        let rows = self.list(
            "SELECT data FROM assets ORDER BY rowid LIMIT 120 OFFSET ?",
            [pos],
        )?;
        self.scan_pos.store(
            if rows.len() < 120 {
                0
            } else {
                pos as u64 + 120
            },
            Ordering::Relaxed,
        );
        let mut changed = false;
        for mut a in rows {
            let missing = self.live(&a).is_err();
            if missing == a.b("missing") {
                continue;
            }
            if missing {
                a["missing"] = json!(true)
            } else {
                clear(&mut a, "missing")
            }
            store(&lock(&self.db), &a)?;
            changed = true;
        }
        if changed {
            self.refresh()
        }
        Ok(())
    }
    pub fn project_exists(&self, p: &str) -> Result<()> {
        if !p.is_empty() {
            ensure!(
                lock(&self.db).query_row(
                    "SELECT count(*) FROM projects WHERE id=?",
                    [id(p)?],
                    |r| r.get::<_, i64>(0)
                )? == 1,
                "项目不存在"
            )
        }
        Ok(())
    }
    fn project_action(&self, v: &V) -> Result<V> {
        let op = v.s("op");
        let k = if op == "create" {
            uid()
        } else {
            id(v.s("id"))?.to_string()
        };
        let _guard = lock(&self.write);
        if op != "create" {
            self.project_exists(&k)?
        }
        match op {
            "add" | "remove" => {
                let a = if op == "add" {
                    self.asset(v.s("asset"))?
                } else {
                    self.any_asset(v.s("asset"))?
                };
                if op == "add" {
                    link(&lock(&self.db), &k, a.s("id"))?;
                } else {
                    lock(&self.db).execute(
                        "DELETE FROM uses WHERE project=? AND asset=?",
                        params![k, a.s("id")],
                    )?;
                }
            }
            "create" | "rename" => {
                let name = text(v.s("name"), 36)?;
                lock(&self.db)
                    .execute(
                        if op == "create" {
                            "INSERT INTO projects (name,id) VALUES(?,?)"
                        } else {
                            "UPDATE projects SET name=? WHERE id=?"
                        },
                        params![name, k],
                    )
                    .context("已有同名项目")?;
            }
            "delete" => {
                ensure!(!self.busy(), "任务进行时无法移除项目");
                lock(&self.db).execute("DELETE FROM projects WHERE id=?", [&k])?;
            }
            _ => bail!("未知项目操作"),
        }
        self.refresh();
        Ok(json!(k))
    }
    pub fn describe(&self, path: &Path, meta: &V, c: &Cancel) -> Result<V> {
        let m = open_regular(path)?.metadata()?;
        ensure!(media_file(path), "请使用支持的音视频或图片格式");
        let info = self.probe(path, c)?;
        let digest = copy_hash(path, None, c)?;
        let again = fs::symlink_metadata(path)?;
        ensure!(
            m.ino() == again.ino()
                && m.len() == again.len()
                && m.ctime_nsec() == again.ctime_nsec()
                && m.ctime() == again.ctime(),
            "读取期间文件有变化"
        );
        let mut a = json!({"id":uid(),"kind":"raw","title":path.file_stem().unwrap_or_default().to_string_lossy(),
   "site":"本地","topic":"未分类","sub":"","created":now(),"favorite":false});
        merge(
            &mut a,
            fields(
                meta,
                &[
                    "kind",
                    "title",
                    "site",
                    "topic",
                    "sub",
                    "created",
                    "url",
                    "bvid",
                    "page",
                    "origin",
                    "author",
                    "description",
                    "comments",
                    "note",
                    "clip",
                    "published",
                    "views",
                    "likes",
                ],
            ),
        );
        merge(&mut a, info);
        merge(
            &mut a,
            json!({"sha":digest,"stamp":stamp(&m),"size":m.len()}),
        );
        Ok(a)
    }
    pub fn remember(&self, a: &V, p: &str) -> Result<()> {
        let mut db = lock(&self.db);
        let tx = db.transaction()?;
        store(&tx, a)?;
        link(&tx, p, a.s("id"))?;
        tx.execute("DELETE FROM file_intents WHERE id=?", [a.s("id")])?;
        tx.commit()?;
        Ok(())
    }
    pub fn move_media(&self, src: &Path, a: &V, p: &str) -> Result<()> {
        let dest = self.absolute(a)?;
        if src == dest {
            return self.remember(a, p);
        }
        ensure!(!dest.try_exists()?, "目标已存在，请修改名称");
        self.project_exists(p)?;
        let intent = json!({"asset":a,"project":p});
        lock(&self.db).execute(
            "INSERT INTO file_intents(id,data) VALUES(?,?)",
            params![a.s("id"), intent.to_string()],
        )?;
        if let Err(error) = publish(src, &dest) {
            if !dest.is_file() || src.is_file() {
                lock(&self.db).execute("DELETE FROM file_intents WHERE id=?", [a.s("id")])?;
            }
            return Err(error);
        }
        interrupt_at("move-media");
        self.verify()?;
        if let Err(error) = self.remember(a, p) {
            if publish(&dest, src).is_ok() {
                lock(&self.db).execute("DELETE FROM file_intents WHERE id=?", [a.s("id")])?;
            }
            return Err(error);
        }
        Ok(())
    }
    pub fn recover_moves(&self) -> Result<()> {
        for row in self.list("SELECT data FROM file_intents", [])? {
            let a = &row["asset"];
            let path = self.absolute(a)?;
            if path.is_file() {
                self.verified(a, &Cancel::new())?;
                self.remember(a, row.s("project"))?;
            } else {
                lock(&self.db).execute("DELETE FROM file_intents WHERE id=?", [a.s("id")])?;
            }
        }
        Ok(())
    }
    pub fn target(&self, a: &V, ext: &str, auto: bool) -> Result<PathBuf> {
        let root = base(a.s("kind"))?;
        let topic = filename(a.s("topic"));
        let mut rel = PathBuf::from(root);
        if root == RAW {
            rel.push(filename(a.s("site")));
            rel.push(format!("{}_{topic}", date(a.n("created", 0))))
        } else {
            rel.push(topic);
        }
        if !a.s("sub").is_empty() {
            rel.push(filename(a.s("sub")));
        }
        let folder = self.path(&rel)?;
        let name = if !a.s("bvid").is_empty() {
            format!("{}_p{} - {}", a.s("bvid"), a.n("page", 1), a.s("title"))
        } else if !a.s("origin").is_empty() && root == RAW {
            format!(
                "{} - {}",
                original_prefix(
                    a.s("site"),
                    a.s("origin").split(':').nth(1).unwrap_or(""),
                    a.n("page", 1)
                ),
                a.s("title")
            )
        } else {
            a.s("title").to_string()
        };
        let base = filename(&name);
        for i in 0..10000 {
            let fname = if i > 0 {
                format!("{base} ({}).{ext}", i + 1)
            } else {
                format!("{base}.{ext}")
            };
            let path = inside(&self.root, rel.join(&fname))?;
            let found = lock(&self.db)
                .query_row(
                    "SELECT id FROM assets WHERE file=? AND trashed=0",
                    [rel.join(&fname).to_string_lossy().as_ref()],
                    |r| r.get::<_, String>(0),
                )
                .optional()?;
            if found.as_deref() == Some(a.s("id")) || found.is_none() && !path.try_exists()? {
                return Ok(folder.join(fname));
            }
            ensure!(auto, "该分类下已有同名文件，请更换名称");
        }
        bail!("同名文件过多")
    }
    pub fn publish_media(
        &self,
        src: &Path,
        meta: &V,
        project: &str,
        dedup: bool,
        c: &Cancel,
    ) -> Result<V> {
        let mut a = self.describe(src, meta, c)?;
        let _guard = lock(&self.write);
        let existing = if dedup {
            self.list("SELECT data FROM assets WHERE sha=? AND trashed=0 AND json_extract(data,'$.kind')='raw'",[a.s("sha")])?.into_iter().find(|v|self.live(v).is_ok())
        } else if !a.s("origin").is_empty() {
            self.list(
                "SELECT data FROM assets WHERE origin=? AND trashed=0",
                [a.s("origin")],
            )?
            .pop()
        } else {
            None
        };
        if let Some(old) = existing {
            ensure!(a["sha"] == old["sha"], "库内已有同编号的其他版本，请先核对");
            let file = self.verified(&old, c)?;
            link(&lock(&self.db), project, old.s("id"))?;
            return Ok(
                json!({"asset":old["id"],"name":old["title"],"path":file,"state":"existing","stage":"已有素材"}),
            );
        }
        let path = self.target(&a, &ext(src), a["kind"] == "raw" || meta.b("allocate"))?;
        a["file"] = json!(path.strip_prefix(&self.root)?);
        c.check()?;
        self.move_media(src, &a, project)?;
        self.refresh();
        Ok(json!({"asset":a["id"],"path":path,"name":a["title"]}))
    }
    pub fn import_file(&self, src: &Path, input: &V, c: &Cancel) -> Result<V> {
        ensure!(
            src.is_absolute() && media_file(src),
            "请选择本机音视频文件或图片"
        );
        let m = open_regular(src)?.metadata()?;
        let file = src.canonicalize()?;
        let project = input.s("project");
        self.project_exists(project)?;
        if let Ok(rel) = file.strip_prefix(&self.root) {
            if rel.starts_with(CLIP) || rel.starts_with(RAW) {
                ensure!(
                    rel.components()
                        .all(|s| !s.as_os_str().to_string_lossy().starts_with('.')),
                    "不支持暂存文件"
                );
                let _guard = lock(&self.write);
                let (item, existing) = self.index_local(rel, project, c)?;
                return Ok(
                    json!({"asset":item["id"],"path":file,"state":if existing{"existing"}else{"done"}}),
                );
            }
            ensure!(!rel.starts_with(DATA), "不能从缓存或回收站导入");
        }
        ensure!(free(&self.root) > m.len() + 4194304, "工作区可用空间不足");
        let stage = Stage::tracked(&self.path(RAW)?, &self.key)?;
        let tmp = stage.0.join(format!("new.{}", ext(src)));
        let digest = copy_hash(src, Some(&tmp), c)?;
        let end = fs::symlink_metadata(src)?;
        ensure!(
            end.ino() == m.ino()
                && end.len() == m.len()
                && end.ctime() == m.ctime()
                && end.ctime_nsec() == m.ctime_nsec()
                && digest == copy_hash(&tmp, None, c)?,
            "复制途中素材变化"
        );
        let title = src.file_stem().unwrap_or_default().to_string_lossy();
        self.publish_media(
            &tmp,
            &json!({"title":title,"topic":text(input.name("category","本地导入"),48)?}),
            project,
            true,
            c,
        )
    }
    pub fn destination(&self, folder: &str) -> Result<PathBuf> {
        let p = Path::new(folder);
        ensure!(
            p.is_absolute() && fs::symlink_metadata(p)?.is_dir(),
            "请指定存在的普通目录"
        );
        let path = p.canonicalize()?;
        ensure!(
            path.parent().is_some()
                && ![RAW, CLIP, DATA, "projects", "exports"]
                    .iter()
                    .any(|f| path.starts_with(self.root.join(f))),
            "请使用工作区管理目录以外的文件夹"
        );
        Ok(path)
    }
    pub fn pin_destination(&self, input: &mut V) -> Result<()> {
        if input.s("folder").is_empty() {
            return Ok(());
        }
        let path = self.destination(input.s("folder"))?;
        let m = fs::symlink_metadata(&path)?;
        let signature = json!({"target":path,"dev":m.dev(),"ino":m.ino()});
        if let Some(prior) = input.get("directoryIdentity") {
            ensure!(prior == &signature, "所选目录已变化，请重新选择")
        } else {
            input["directoryIdentity"] = signature;
        }
        Ok(())
    }
    pub fn checked_destination(&self, input: &V) -> Result<PathBuf> {
        let path = self.destination(input.s("folder"))?;
        let m = fs::symlink_metadata(&path)?;
        ensure!(
            input["directoryIdentity"] == json!({"target":path,"dev":m.dev(),"ino":m.ino()}),
            "目标目录已断开或被替换，请重新选择"
        );
        Ok(path)
    }
    pub fn download(&self, input: &V, c: &Cancel) -> Result<V> {
        let link_input = input.field("link")?;
        let project = input.s("project");
        self.project_exists(project)?;
        let folder = if input.s("folder").is_empty() {
            None
        } else {
            Some(self.checked_destination(input)?)
        };
        let inspected = self.connector(
            &json!({"op":"inspect","resolve":true,"links":[link_input]}),
            c,
        )?;
        let post = &inspected[0];
        ensure!(post["error"].is_null(), "{}", post.s("error"));
        let site = post.field("site")?;
        let page = post.range("page", 1, 1, 100000)?;
        let key = post.name("key", post.s("url"));
        let max_height = match input.n("height", 0) {
            0 if site == "B站" => 1080,
            h => h,
        };
        // The connector and yt-dlp limit the encoded height. The catalog
        // stores dimensions after applying the stream's rotation.
        let oversized = |a: &V| {
            let dimension = if a.n("rotation", 0) % 180 == 90 {
                "width"
            } else {
                "height"
            };
            max_height > 0 && a.n(dimension, 0) > max_height
        };
        let limit_error = "已有视频超过清晰度上限，原文件已保留。请更换保存目录或调整上限。";
        let matches = |a: &V| {
            if site == "SoundCloud" {
                a.b("audio")
            } else {
                a.n("width", 0) > 0
            }
        };
        let existing = |k: &str| -> Result<Option<V>> {
            if let Some(dir) = folder.as_ref() {
                let prefix = format!("{} - ", original_prefix(site, k, page));
                let mut over_limit = false;
                for entry in fs::read_dir(dir)? {
                    let e = entry?;
                    let path = e.path();
                    if !e.file_type()?.is_file()
                        || !e.file_name().to_string_lossy().starts_with(&prefix)
                        || !media_file(&path)
                        || picture(&path)
                    {
                        continue;
                    }
                    if let Ok(info) = self.probe(&path, c) {
                        if !matches(&info) {
                            continue;
                        }
                        if oversized(&info) {
                            over_limit = true;
                            continue;
                        }
                        return Ok(Some(
                            json!({"path":path,"state":"existing","name":e.file_name().to_string_lossy(),"stage":"已有文件"}),
                        ));
                    }
                }
                ensure!(!over_limit, limit_error);
            } else {
                let origin = format!("{site}:{k}:{page}");
                if let Some(item) = self
                    .list(
                        "SELECT data FROM assets WHERE origin=? AND trashed=0",
                        [&origin],
                    )?
                    .pop()
                {
                    let file = self.verified(&item, c)?;
                    ensure!(matches(&item), "已有文件的媒体类型不符");
                    ensure!(!oversized(&item), limit_error);
                    link(&lock(&self.db), project, item.s("id"))?;
                    return Ok(Some(
                        json!({"asset":item["id"],"path":file,"state":"existing","name":item["title"],"stage":"已有素材"}),
                    ));
                }
            }
            Ok(None)
        };
        if let Some(r) = existing(key)? {
            return Ok(r);
        }
        let parent = folder.clone().unwrap_or(self.path(RAW)?);
        let identity = fs::metadata(&parent)?;
        let stage = Stage::new(&parent)?;
        let result = self.connector(
            &json!({"op":"download","url":post["url"],"dir":stage.0,"height":input["height"]}),
            c,
        )?;
        ensure!(
            result["site"] == site && result.n("page", 1) == page,
            "作品平台或分 P 有变化，未保存"
        );
        let final_key = result.name("key", key);
        if site == "B站" && key.starts_with("BV") {
            ensure!(key == final_key, "作品编号变化，未保存");
        }
        if let Some(r) = existing(final_key)? {
            return Ok(r);
        }
        let file = inside(&stage.0, result.field("file")?)?;
        ensure!(
            file.parent() == Some(&stage.0)
                && media_file(&file)
                && !picture(&file)
                && matches(&self.probe(&file, c)?),
            "下载结果的媒体流不完整"
        );
        c.check()?;
        let title = result.name("title", final_key);
        if let Some(dir) = folder {
            let current = fs::symlink_metadata(&dir)?;
            ensure!(
                current.is_dir()
                    && current.ino() == identity.ino()
                    && current.dev() == identity.dev()
                    && dir == self.checked_destination(input)?,
                "保存目录已变化"
            );
            let dst = dir.join(format!(
                "{}.{}",
                filename(&format!(
                    "{} - {title}",
                    original_prefix(site, final_key, page)
                )),
                ext(&file)
            ));
            publish(&file, &dst)?;
            return Ok(json!({"name":title,"path":dst}));
        }
        let mut meta = fields(
            &result,
            &[
                "author",
                "published",
                "views",
                "likes",
                "description",
                "url",
            ],
        );
        merge(
            &mut meta,
            json!({"title":title,"site":site,"page":page,"origin":format!("{site}:{final_key}:{page}"),"topic":input.name("category","链接下载")}),
        );
        if site == "B站" {
            meta["bvid"] = json!(final_key);
            if self.runtime.bili() && !input.b("noComments") {
                if let Ok(data)=self.connector(&json!({"op":"query","query":{"kind":"detail","query":post["url"]},"commentsOnly":true}),c){meta["comments"]=data[0]["comments"].clone();}
            }
        }
        self.publish_media(&file, &meta, project, false, c)
    }
    pub(crate) fn ensure_unreferenced(&self, k: &str) -> Result<()> {
        let db = lock(&self.db);
        let present = |sql: &str| -> Result<bool> {
            Ok(db.query_row(sql, [k], |r| r.get::<_, i64>(0))? != 0)
        };
        ensure!(
            !present("SELECT count(*) FROM uses WHERE asset=?")?,
            "请先从引用此素材的项目中移除它"
        );
        ensure!(
            !present("SELECT count(*) FROM assets WHERE json_extract(data,'$.clip.source')=?")?,
            "仍有个人片段引用原片"
        );
        ensure!(
            !present("SELECT count(*) FROM film_versions WHERE instr(data,?)>0")?,
            "剪辑工程或历史版本仍在使用素材"
        );
        ensure!(!present("SELECT count(*) FROM productions WHERE instr(data,?)>0 AND state NOT IN ('cancelled','done')")?,"制作任务仍在使用素材");
        Ok(())
    }
    fn asset_action(&self, method: &str, v: &V) -> Result<V> {
        let _guard = lock(&self.write);
        let key = id(v.s("id"))?;
        let op = if method == "asset" { v.s("op") } else { method };
        ensure!(
            op == "favorite" || !self.busy(),
            "有任务在使用素材，请等待任务结束"
        );
        let mut a = self.any_asset(key)?;
        match op {
            "favorite" => {
                a["favorite"] = json!(!a.b("favorite"));
                store(&lock(&self.db), &a)?;
            }
            "forget" | "trash.purge" => {
                let _edits = lock(&self.edit);
                self.ensure_unreferenced(key)?;
                if op == "forget" {
                    ensure!(self.live(&a).is_err(), "有效素材请先移至回收站");
                    lock(&self.db).execute("DELETE FROM assets WHERE id=?", [key])?;
                } else {
                    ensure!(
                        a.n("trashed", 0) > 0 && a["trashed"] == v["trashed"],
                        "回收站记录已变化"
                    );
                    let file = self.verified(&a, &Cancel::new())?;
                    let mut db = lock(&self.db);
                    let tx = db.transaction()?;
                    ensure!(
                        tx.execute(
                            "DELETE FROM assets WHERE id=? AND trashed=?",
                            params![key, a.n("trashed", 0)]
                        )? == 1,
                        "记录已变化"
                    );
                    fs::remove_file(&file)?;
                    tx.commit()?;
                }
            }
            "trash" | "restore" | "rename" => {
                let src = self.verified(&a, &Cancel::new())?;
                match op {
                    "trash" => {
                        ensure!(a.n("trashed", 0) == 0, "已在回收站");
                        a["trashed"] = json!(now());
                    }
                    "restore" => {
                        ensure!(a.n("trashed", 0) > 0, "素材尚未移入回收站");
                        clear(&mut a, "trashed");
                        if !a.s("origin").is_empty()
                            && !self
                                .list(
                                    "SELECT data FROM assets WHERE origin=? AND trashed=0",
                                    [a.s("origin")],
                                )?
                                .is_empty()
                        {
                            a["originalOrigin"] = a["origin"].take();
                        }
                        if self.absolute(&a)?.try_exists()? {
                            a["file"] = json!(self
                                .target(&a, &ext(&src), true)?
                                .strip_prefix(&self.root)?);
                        }
                    }
                    _ => {
                        ensure!(a.n("trashed", 0) == 0, "请先恢复素材");
                        a["title"] = json!(component(v.s("title"), 100)?);
                        a["topic"] = json!(component(v.s("category"), 48)?);
                        a["sub"] = json!(if v.s("sub").is_empty() {
                            ""
                        } else {
                            component(v.s("sub"), 48)?
                        });
                        a["file"] = json!(self
                            .target(&a, &ext(&src), false)?
                            .strip_prefix(&self.root)?);
                    }
                }
                self.move_media(&src, &a, "")?;
            }
            "reconnect" => {
                let stop = Cancel::new();
                let _lease = self.jobs.try_exclusive(&stop)?;
                ensure!(!self.stopping.load(Ordering::Acquire), "引擎正在停止");
                let src = PathBuf::from(v.field("file")?);
                ensure!(src.is_absolute() && media_file(&src), "请选择本机媒体文件");
                let intended = self.absolute(&a)?;
                let temp = Stage::tracked(&self.path(base(a.s("kind"))?)?, &self.key)?;
                let local = temp.0.join(format!("source.{}", ext(&intended)));
                let same = src.canonicalize()? == intended;
                if !same {
                    ensure!(
                        free(&self.root) > a.n("size", 0) as u64 + 1048576,
                        "工作区没有足够的重连空间"
                    );
                }
                ensure!(
                    copy_hash(&src, if same { None } else { Some(&local) }, &stop)? == a.s("sha"),
                    "内容与原始文件不符"
                );
                hold_at("reconnect", &stop)?;
                self.verify()?;
                stop.check()?;
                if !same && intended.try_exists()? {
                    ensure!(a.n("trashed", 0) == 0, "回收站内有同名文件，请先核对");
                    let mut other = a.clone();
                    other["id"] = json!(uid());
                    a["file"] = json!(self
                        .target(&other, &ext(&intended), true)?
                        .strip_prefix(&self.root)?);
                }
                let from = if same { &intended } else { &local };
                ensure!(
                    copy_hash(from, None, &stop)? == a.s("sha"),
                    "重新定位副本校验失败"
                );
                self.verify()?;
                stop.check()?;
                a["stamp"] = json!(stamp(&fs::symlink_metadata(from)?));
                clear(&mut a, "hashMismatch");
                clear(&mut a, "missing");
                self.move_media(from, &a, "")?;
            }
            _ => bail!("未知素材操作"),
        }
        self.refresh();
        Ok(json!(true))
    }

    pub fn catalog_action(self: &Arc<Self>, method: &str, a: &V) -> Result<V> {
        ensure!(
            !self.jobs.maintenance() || matches!(method, "library_search" | "storage.usage"),
            "正在维护工作区，请稍后操作"
        );
        match method {
            "library_search" => {
                let n = a.range("limit", 50, 1, 500)?;
                let offset = a.range("offset", 0, 0, 100000000)?;
                Ok(V::Array(
                    self.available_assets(a, false, offset as usize, n as usize)?
                        .iter()
                        .map(display_meta)
                        .collect(),
                ))
            }
            "import_assets" | "import" => {
                self.project_exists(a.s("project"))?;
                let mut inputs = Vec::new();
                for file in a.arr("files") {
                    let p = Path::new(file.as_str().context("请提供文件路径")?);
                    ensure!(p.is_absolute(), "请提供完整文件路径");
                    let name = p.file_name().context("未指定文件")?.to_string_lossy();
                    inputs.push((
                        name.to_string(),
                        json!({"file":p,"project":a["project"],"category":a["category"]}),
                    ));
                }
                Ok(json!(self.enqueue("import", inputs, a)?))
            }
            "submit_download" | "download" => {
                self.project_exists(a.s("project"))?;
                ensure!(
                    (1..=50).contains(&a.arr("links").len()),
                    "一次可提交 1 至 50 条作品"
                );
                let h = a.range("height", 0, 0, 2160)?;
                ensure!(
                    matches!(h, 0 | 360 | 480 | 720 | 1080 | 1440 | 2160),
                    "清晰度无效"
                );
                let cat = component(a.name("category", "链接下载"), 48)?;
                if !a.s("folder").is_empty() {
                    ensure!(a.s("session").is_empty(), "助手仅可下载到素材库");
                    self.destination(a.s("folder"))?;
                }
                let mut seen = HashSet::new();
                let mut inputs = vec![];
                for s in a.arr("links") {
                    let url = text(s.as_str().context("作品链接要求文本")?, 4096)?;
                    if seen.insert(url) {
                        inputs.push((url.chars().take(80).collect(),json!({"link":url,"url":url,"height":h,"category":cat,"project":a["project"],"folder":a["folder"]})))
                    }
                }
                Ok(json!(self.enqueue("download", inputs, a)?))
            }
            "project" => self.project_action(a),
            "asset" | "trash.purge" | "reconnect" => self.asset_action(method, a),
            "storage.usage" => Ok(
                json!({"exports":dir_size(&self.path("exports")?),"projects":dir_size(&self.path("projects")?),
    "index":dir_size(&self.data).saturating_sub(dir_size(&self.cache)),"trash":dir_size(&self.data.join("trash")),"cache":dir_size(&self.cache)}),
            ),
            "cache.clear" => {
                ensure!(!self.busy(), "正在处理，请稍后清理");
                let _permit = self
                    .jobs
                    .enter(crate::task::Lane::Maintenance, &Cancel::new())?;
                for folder in [
                    "proxy", "thumb", "segments", "review", "wave", "scrub", "frame",
                ] {
                    let path = inside(&self.cache, folder)?;
                    if path.is_dir() {
                        fs::remove_dir_all(path)?
                    }
                }
                lock(&self.db).execute("DELETE FROM final_segments", [])?;
                lock(&self.db).execute("UPDATE jobs SET data=json_set(json_remove(data,'$.variants','$.variantHashes','$.resume'),'$.ready',json('false')) WHERE json_extract(data,'$.kind')='compare'",[])?;
                *lock(&self.disk_stats) = (0, 0);
                self.refresh();
                Ok(json!(true))
            }
            "legacy" => self.preview_old(a),
            "scan" | "migration" | "backup" => {
                let (label, input) = match method {
                    "scan" => ("扫描两个素材库", json!({})),
                    "migration" => {
                        let v = lock(&self.legacy).clone();
                        ensure!(
                            v["signature"].is_string() && v["signature"] == a["signature"],
                            "请先确认迁移预览"
                        );
                        ("导入旧版素材", fields(&v, &["root", "signature"]))
                    }
                    _ => (
                        "创建工作区备份",
                        json!({"folder":a.field("folder")?,"includeExports":a["includeExports"]!=false}),
                    ),
                };
                Ok(self
                    .enqueue(method, vec![(label.into(), input)], a)?
                    .remove(0))
            }
            _ => bail!("不支持的命令 {method}"),
        }
    }
}
