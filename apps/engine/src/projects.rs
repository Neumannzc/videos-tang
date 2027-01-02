//! A committed SQLite version is the authoritative source. A small outbox
//! finishes materialising portable JSON on restart, even after loss of power.
mod voice;
use crate::{
    common::*,
    storage::{records, strings},
    studio,
};
use std::collections::{BTreeSet, HashMap};
fn publishing(k: &str) -> String {
    format!("publish-film:{k}")
}
fn plan(db: &Connection, k: &str, rev: i64, data: V) -> Result<()> {
    db.execute("INSERT INTO film_pending VALUES(?,?)", params![k, rev])?;
    db.execute(
        "INSERT INTO native_state VALUES(?,?)",
        params![publishing(k), data.to_string()],
    )?;
    Ok(())
}
fn put_new(path: &Path, v: &V) -> Result<()> {
    if path.try_exists()? {
        ensure!(
            read_json(path)? == *v,
            "已有同名工程文件，内容不同，请先核对"
        );
        return Ok(());
    }
    let parent = path.parent().context("工程目录缺失")?;
    let stage = Stage::new(parent)?;
    let blob = stage.0.join("version");
    save(&blob, v)?;
    publish(&blob, path)
}
use rusqlite::Connection;
fn version(f: &V) -> String {
    format!("{}-{}.json", f.n("revision", 0), f.n("updated", 0))
}
fn insert(db: &Connection, f: &V, visible: bool) -> Result<()> {
    ensure!(db.execute("INSERT INTO film_versions(film,revision,stamp,data,visible) VALUES(?,?,?,?,?)
 ON CONFLICT(film,revision) DO UPDATE SET visible=max(visible,excluded.visible) WHERE data=excluded.data",
 params![f.s("id"),f.n("revision",0),f.n("updated",0),f.to_string(),visible])?==1,"工程存在同号异内容的修订，请核对历史版本");
    Ok(())
}
fn entries(db: &Connection, k: &str) -> Result<Vec<V>> {
    records(db,"SELECT json_object('revision',revision,'at',stamp,'file',revision||'-'||stamp||'.json') FROM film_versions WHERE film=? AND visible=1 ORDER BY revision DESC",[k])
}
fn catalog_by_commit(db: &Connection) -> Result<Vec<V>> {
    // Each save inserts a new revision. Use its insertion order, not the
    // project's random id or creation order. Keep missing versions recoverable.
    records(
        db,
        "SELECT json_object('id',c.id,'revision',c.revision,'archived',c.archived)
         FROM film_catalog c LEFT JOIN film_versions v ON v.film=c.id AND v.revision=c.revision
         ORDER BY v.rowid DESC,c.id",
        [],
    )
}
fn history_path(s: &str) -> bool {
    s.strip_suffix(".json")
        .and_then(|x| x.split_once('-'))
        .is_some_and(|(a, b)| a.parse::<u64>().is_ok() && b.parse::<u64>().is_ok())
}
fn card_identity(file: &Path) -> Result<String> {
    use std::os::unix::fs::MetadataExt;
    let m = fs::symlink_metadata(file)?;
    ensure!(m.is_file(), "当前工程文件无效");
    Ok(format!(
        "{}:{}:{}:{}:{}:{}:{}",
        m.dev(),
        m.ino(),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec()
    ))
}
fn remember_card(db: &Connection, f: &V, identity: &str) {
    // A failed optimization must never roll back a committed project.
    let _ = db.execute(
        "INSERT OR REPLACE INTO project_cards(film,revision,identity,data) VALUES(?,?,?,?)",
        params![f.s("id"), f.n("revision", 0), identity, card(f).to_string()],
    );
}
fn card(f: &V) -> V {
    let mut v = fields(
        f,
        &[
            "id", "name", "revision", "updated", "width", "height", "fps", "note",
        ],
    );
    let refs = f
        .arr("items")
        .iter()
        .filter_map(|i| i["asset"].as_str())
        .collect::<BTreeSet<_>>();
    merge(
        &mut v,
        json!({"duration":studio::duration(f),"items":f.arr("items").len(),"sources":refs}),
    );
    v
}
impl Engine {
    // A successful save publishes SQLite first, then the portable files.
    // Hold the shared guard across both reads so a normal write never looks
    // like crash recovery. Editors acquire edit -> publication -> db, in
    // that order. Readers only need the last two, including during delivery.
    fn read_films(&self) -> std::sync::RwLockReadGuard<'_, ()> {
        self.film_publication
            .read()
            .unwrap_or_else(|e| e.into_inner())
    }
    fn publish_films(&self) -> std::sync::RwLockWriteGuard<'_, ()> {
        self.film_publication
            .write()
            .unwrap_or_else(|e| e.into_inner())
    }
    fn film_path(&self, k: &str, child: &str) -> Result<PathBuf> {
        self.path(format!("projects/{}/{child}", id(k)?))
    }
    fn index_old_film(&self, k: &str) -> Result<()> {
        let cur = read_json(&self.film_path(k, "project.json")?)?;
        studio::validate(&cur)?;
        ensure!(cur["id"] == k, "工程目录编号错误");
        let (revision, mut history) = lock(&self.db)
            .query_row(
                "SELECT revision,history FROM film_catalog WHERE id=?",
                [k],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?
            .unwrap_or((cur.n("revision", 0), "[]".into()));
        ensure!(revision == cur.n("revision", 0), "当前工程和清单版本不同");
        let mut names = serde_json::from_str::<BTreeSet<String>>(&history)?;
        let folder = self.film_path(k, "history")?;
        if folder.is_dir() {
            for entry in fs::read_dir(&folder)? {
                let name = entry?.file_name().to_string_lossy().into_owned();
                if history_path(&name) {
                    names.insert(name);
                }
            }
        }
        let archived = self.film_path(k, ".archived")?.exists();
        let mut db = lock(&self.db);
        let tx = db.transaction()?;
        for file in &names {
            ensure!(history_path(file), "历史路径格式无效");
            let f = read_json(&inside(&folder, file)?)?;
            studio::validate(&f)?;
            ensure!(
                version(&f) == *file && f["id"] == k && f.n("revision", 0) <= revision,
                "历史版本不一致"
            );
            if f["revision"] == cur["revision"] {
                ensure!(f == cur, "同版历史不匹配")
            }
            insert(&tx, &f, true)?;
        }
        history = serde_json::to_string(&names)?;
        insert(&tx, &cur, false)?;
        tx.execute(
            "INSERT OR REPLACE INTO film_catalog VALUES(?,?,?,?)",
            params![k, revision, history, archived],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn restore_films(&self) -> Result<()> {
        let pending = strings(&lock(&self.db), "SELECT id FROM film_pending", [])?;
        for k in pending {
            if let Err(e) = self.materialize(&k) {
                self.verify()?;
                self.notify(
                    "warning",
                    json!(format!(
                        "工程 {} 已有保存记录，请检查磁盘或从历史恢复 · {e}",
                        k.chars().take(6).collect::<String>()
                    )),
                );
            }
        }
        for entry in fs::read_dir(self.path("projects")?)? {
            let entry = entry?;
            let k = entry.file_name().to_string_lossy().into_owned();
            if !valid_id(&k) || !entry.file_type()?.is_dir() {
                continue;
            }
            let count = lock(&self.db).query_row(
                "SELECT count(*) FROM film_versions WHERE film=?",
                [&k],
                |r| r.get::<_, i64>(0),
            )?;
            if count == 0 {
                if let Err(e) = self.index_old_film(&k) {
                    self.notify(
                        "warning",
                        json!(format!("旧工程 {} 需要恢复 · {e}", &k[..6])),
                    );
                    lock(&self.db)
                        .execute("INSERT OR IGNORE INTO film_catalog VALUES(?,0,'[]',0)", [k])?;
                }
            }
        }
        Ok(())
    }
    fn current_film(&self, k: &str) -> Result<V> {
        self.one("SELECT v.data FROM film_versions v JOIN film_catalog c ON c.id=v.film AND c.revision=v.revision WHERE c.id=?",[id(k)?])
    }
    fn is_pending(&self, k: &str) -> Result<bool> {
        Ok(lock(&self.db).query_row(
            "SELECT EXISTS(SELECT 1 FROM film_pending WHERE id=?)",
            [id(k)?],
            |r| r.get(0),
        )?)
    }
    fn materialize(&self, k: &str) -> Result<()> {
        // The outbox records the exact previous content, changed snapshots and
        // expired snapshots. A failed write must never cause a directory sweep.
        let f = self.current_film(k)?;
        studio::validate(&f)?;
        let rev = f.n("revision", 0);
        ensure!(f["id"] == k, "工程编号不同");
        let data=self.one("SELECT data FROM native_state JOIN film_pending p ON p.id=? AND p.revision=? WHERE key=?",params![k,rev,publishing(k)])?;
        let file = self.film_path(k, "project.json")?;
        let archive = self.film_path(k, ".archived")?;
        if data["archive"].is_boolean() {
            ensure!(read_json(&file)? == f, "工程文件已变化，暂缓归档操作");
            if data.b("archive") {
                put_new(&archive, &data["marker"])?;
            } else if archive.try_exists()? {
                ensure!(
                    read_json(&archive)? == data["marker"],
                    "归档标记已变化，请先核对"
                );
                fs::remove_file(&archive)?;
                sync_dir(archive.parent().unwrap())?;
            }
        } else {
            ensure!(!archive.try_exists()?, "归档标记已变化，请先核对");
            let history = self.film_path(k, "history")?;
            mkdir(&history)?;
            for id in data.arr("snapshots") {
                let old = self.one(
                    "SELECT data FROM film_versions WHERE film=? AND revision=? AND visible=1",
                    params![k, id.as_i64()],
                )?;
                ensure!(old["id"] == k && old["revision"] == *id, "历史版本不符");
                put_new(&inside(&history, version(&old))?, &old)?;
            }
            // Never replace a manual edit, even if it kept the prior revision number.
            self.verify()?;
            if file.try_exists()? {
                let previous = read_json(&file)?;
                if previous != f {
                    ensure!(
                        previous["id"] == k
                            && previous.n("revision", 0) == rev - 1
                            && data["previous"] == sha(previous.to_string()),
                        "工程文件已外部修改，请先核对"
                    );
                    save(&file, &f)?;
                }
            } else {
                put_new(&file, &f)?;
            }
            sync_dir(file.parent().unwrap())?;
            if rev == 1 {
                sync_dir(&self.path("projects")?)?;
            }
            for retired in data.arr("retired") {
                let name = retired.s("name");
                if !history_path(name) {
                    continue;
                }
                let cleanup = (|| -> Result<()> {
                    let path = inside(&history, name)?;
                    if path.try_exists()? && retired["digest"] == sha(read_json(&path)?.to_string())
                    {
                        fs::remove_file(path)?;
                        sync_dir(&history)?;
                    }
                    Ok(())
                })();
                if let Err(e) = cleanup {
                    self.notify("warning", json!(format!("已保留历史文件 {name} · {e}")));
                }
            }
        }
        self.verify()?;
        let mut db = lock(&self.db);
        let tx = db.transaction()?;
        ensure!(
            tx.execute(
                "DELETE FROM film_pending WHERE id=? AND revision=?",
                params![k, rev]
            )? == 1,
            "待保存工程编号不匹配"
        );
        tx.execute("DELETE FROM native_state WHERE key=?", [publishing(k)])?;
        tx.commit()?;
        if let Ok(identity) = card_identity(&file) {
            remember_card(&db, &f, &identity);
        }
        Ok(())
    }
    pub fn film(&self, k: &str) -> Result<V> {
        let _published = self.read_films();
        self.published_film(k)
    }
    // Caller holds a shared publication guard for the entire operation.
    fn published_film(&self, k: &str) -> Result<V> {
        let f = self.current_film(k)?;
        ensure!(
            f["id"] == k && !self.is_pending(k)?,
            "工程仍有待恢复的保存记录，请检查磁盘或从历史版本另存"
        );
        let archived: bool = lock(&self.db).query_row(
            "SELECT archived FROM film_catalog WHERE id=? AND revision=?",
            params![k, f.n("revision", 0)],
            |r| r.get(0),
        )?;
        let marker = self.film_path(k, ".archived")?;
        ensure!(
            archived == marker.try_exists()? && (!archived || read_json(&marker)?.n("at", 0) > 0),
            "工程归档标记已变化"
        );
        let file = self.film_path(k, "project.json")?;
        ensure!(
            read_json(&file).context("当前工程缺失或损坏，可以从历史版本恢复")? == f,
            "工程文件已变化，请核对后恢复"
        );
        studio::validate(&f)?;
        Ok(f)
    }
    pub fn history(&self, k: &str) -> Result<Vec<V>> {
        let _published = self.read_films();
        let mut rows = entries(&lock(&self.db), id(k)?)?;
        if self.published_film(k).is_err() {
            if let Ok(f) = self.current_film(k) {
                if f["id"] == k
                    && studio::validate(&f).is_ok()
                    && !rows.iter().any(|v| v["revision"] == f["revision"])
                {
                    rows.insert(0,json!({"revision":f["revision"],"at":f["updated"],"file":version(&f),"recovery":true}));
                }
            }
        }
        Ok(rows)
    }
    pub fn check_films(&self) -> Result<()> {
        let keys = strings(&lock(&self.db), "SELECT id FROM film_catalog", [])?;
        for k in keys {
            self.film(&k)?;
            // Retain one revision at a time. A single project may have forty large
            // historical timelines and thousands of repeated references.
            let versions = {
                let db = lock(&self.db);
                let mut st =
                    db.prepare("SELECT revision,visible FROM film_versions WHERE film=?")?;
                let rows =
                    st.query_map([&k], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?)))?;
                rows.collect::<rusqlite::Result<Vec<_>>>()?
            };
            let mut checked = HashMap::<String, String>::new();
            for (rev, visible) in versions {
                let v = self.one(
                    "SELECT data FROM film_versions WHERE film=? AND revision=?",
                    params![&k, rev],
                )?;
                ensure!(v["id"] == k && v["revision"] == rev, "工程版本记录不符");
                if visible {
                    ensure!(
                        read_json(&self.film_path(&k, &format!("history/{}", version(&v)))?)? == v,
                        "工程历史文件已变化"
                    );
                }
                for i in v.arr("items").iter().filter(|i| i["asset"].is_string()) {
                    let id = i.s("asset");
                    if !checked.contains_key(id) {
                        checked.insert(id.to_owned(), self.any_asset(id)?.field("sha")?.to_owned());
                    }
                    ensure!(i["sha"] == checked[id], "工程引用的素材版本不同");
                }
            }
        }
        Ok(())
    }
    // Only for displaying the picker. All reads for editing, planning,
    // recovery and delivery still use film() and validate the entire version.
    fn grid_card(&self, k: &str, revision: i64, archived: bool) -> Result<V> {
        let file = self.film_path(k, "project.json")?;
        let identity = card_identity(&file)?;
        let marker = self.film_path(k, ".archived")?;
        ensure!(
            archived == marker.try_exists()? && (!archived || read_json(&marker)?.n("at", 0) > 0),
            "工程归档标记已变化"
        );
        let data:Option<String>=lock(&self.db).query_row(
            "SELECT data FROM project_cards WHERE film=?1 AND revision=?2 AND identity=?3 AND NOT EXISTS(SELECT 1 FROM film_pending WHERE id=?1)",
            params![k,revision,identity],|r|r.get(0)).optional()?;
        if let Some(summary) = data.and_then(|s| serde_json::from_str::<V>(&s).ok()) {
            if summary["id"] == k
                && summary["revision"] == revision
                && summary["sources"].is_array()
            {
                return Ok(summary);
            }
        }
        let f = self.published_film(k)?;
        if !self.jobs.maintenance()
            && f["revision"] == revision
            && card_identity(&file)? == identity
        {
            remember_card(&lock(&self.db), &f, &identity);
        }
        Ok(card(&f))
    }
    pub fn film_cards(&self) -> Result<V> {
        self.list_cards(false)
    }
    fn list_cards(&self, grid: bool) -> Result<V> {
        let _published = self.read_films();
        let rows = catalog_by_commit(&lock(&self.db))?;
        let mut out = vec![];
        for row in rows {
            let key = row.s("id");
            let archived = row.n("archived", 0) != 0;
            let result = if grid {
                self.grid_card(key, row.n("revision", 0), archived)
            } else {
                self.published_film(key).map(|v| card(&v))
            };
            let mut info = match result {
                Ok(v) => v,
                Err(_) => {
                    let mut row = card(&studio::project(
                        &format!("需要恢复 · {}", key.chars().take(6).collect::<String>()),
                        1280,
                        720,
                        30.,
                    ));
                    row["damaged"] = json!(true);
                    row["id"] = json!(key);
                    row
                }
            };
            info["archived"] = json!(archived);
            out.push(info);
        }
        // Stable sort keeps the last committed revision first within a millisecond.
        out.sort_by_key(|a| std::cmp::Reverse(a.n("updated", 0)));
        Ok(json!(out))
    }
    pub fn create_film(&self, v: &V) -> Result<V> {
        self.commit_film(v, true, true, false, None)
    }
    pub fn commit_film(
        &self,
        v: &V,
        create: bool,
        checkpoint: bool,
        recover: bool,
        fixed: Option<&str>,
    ) -> Result<V> {
        self.commit_with_base(v, create, checkpoint, recover, fixed, None)
    }
    pub(crate) fn commit_transcript(&self, v: &V, source: V) -> Result<V> {
        self.commit_with_base(v, true, true, false, None, Some(source))
    }
    // A text edit and its full-length original share a single catalog
    // transaction and a single recoverable filesystem publication.
    fn commit_with_base(
        &self,
        v: &V,
        create: bool,
        checkpoint: bool,
        recover: bool,
        fixed: Option<&str>,
        mut base: Option<V>,
    ) -> Result<V> {
        let _guard = lock(&self.edit);
        self.verify()?;
        let mut f = v.clone();
        ensure!(f.is_object(), "缺少剪辑工程");
        if create {
            let created = if fixed.is_some() {
                f.n("created", now() as i64)
            } else {
                now() as i64
            };
            merge(
                &mut f,
                json!({"id":fixed.map(String::from).unwrap_or_else(uid),"revision":i64::from(base.is_some()),"updated":now(),"created":created}),
            );
        }
        studio::validate(&f)?;
        let k = f.s("id").to_owned();
        if let Some(original) = &mut base {
            merge(
                original,
                fields(&f, &["id", "created", "updated", "revision"]),
            );
            studio::validate(original)?;
            self.check_references(original)?;
        }
        let parent = self.path(format!("projects/{k}"))?;
        let rev = f.n("revision", 0);
        let timestamp = now() as i64;
        let pending = self.is_pending(&k)?;
        if pending {
            let _publishing = self.publish_films();
            self.materialize(&k)?;
        }
        let mut previous = None;
        if create {
            ensure!(!parent.try_exists()?, "工程目录已存在");
            if !recover {
                self.check_sources(&f, false, &Cancel::new())?;
            } else {
                self.check_references(&f)?;
            }
        } else {
            let old = self.film(&k)?;
            if pending
                && old["revision"] == rev + 1
                && crate::planning::digest(&old)? == crate::planning::digest(&f)?
            {
                self.notify("films", json!(k));
                return Ok(old);
            }
            ensure!(old["revision"] == rev, "工程已更新，请重新打开或另存为副本");
            ensure!(
                !self.film_path(&k, ".archived")?.try_exists()?,
                "请先恢复已归档的工程"
            );
            ensure!(old["created"] == f["created"], "工程身份已变化");
            let history = self.film_path(&k, "history")?;
            ensure!(
                !history.try_exists()? || history.is_dir(),
                "工程历史目录无效"
            );
            self.check_references(&f)?;
            previous = Some(sha(old.to_string()));
        }
        f["revision"] = json!(rev + 1);
        f["updated"] = json!(timestamp);
        ensure!(
            free(&self.root)
                > 1048576
                    + 4 * (f.to_string().len() + base.as_ref().map_or(0, |b| b.to_string().len()))
                        as u64,
            "可用空间不足，无法保存工程"
        );
        let _publishing = self.publish_films();
        {
            let mut db = lock(&self.db);
            let tx = db.transaction()?;
            let mut snapshots = vec![];
            if create {
                tx.execute(
                    "INSERT INTO film_catalog VALUES(?,?,'[]',0)",
                    params![k, rev],
                )?;
                if let Some(original) = &base {
                    insert(&tx, original, true)?;
                    snapshots.push(rev);
                }
            } else {
                let last = tx.query_row(
                    "SELECT COALESCE(max(stamp),0) FROM film_versions WHERE film=? AND visible=1",
                    [&k],
                    |r| r.get::<_, i64>(0),
                )?;
                if timestamp-last>=60000&&tx.execute("UPDATE film_versions SET visible=1 WHERE film=? AND revision=? AND visible=0",params![k,rev])?==1{
     snapshots.push(rev);
    }
            }
            insert(&tx, &f, create || checkpoint)?;
            if create || checkpoint {
                snapshots.push(rev + 1);
            }
            let expired=records(&tx,"DELETE FROM film_versions WHERE film=?1 AND revision<>?2 AND (visible=0 OR revision NOT IN (SELECT revision FROM film_versions WHERE film=?1 AND visible=1 ORDER BY revision DESC LIMIT 40)) RETURNING CASE WHEN visible=1 THEN data ELSE 'null' END",params![k,rev+1])?;
            let retired = expired
                .iter()
                .filter(|v| v.is_object())
                .map(|v| json!({"name":version(v),"digest":sha(v.to_string())}))
                .collect::<Vec<_>>();
            let history = entries(&tx, &k)?
                .iter()
                .map(|v| v.s("file").to_owned())
                .collect::<Vec<_>>();
            ensure!(tx.execute("UPDATE film_catalog SET revision=?,history=? WHERE id=? AND revision=? AND archived=0",params![rev+1,serde_json::to_string(&history)?,k,rev])?==1,"清单已更新，请重新打开");
            plan(
                &tx,
                &k,
                rev + 1,
                json!({"previous":previous,"retired":retired,"snapshots":snapshots}),
            )?;
            if crate::server::operation_is("create_rough_cut") {
                crate::server::receipt(&tx, &f)?;
            }
            tx.commit()?;
        }
        if !create {
            interrupt_at("film-save");
            #[cfg(feature = "fault-injection")]
            hold_at("film-save", &Cancel::new())?;
        }
        if fixed.is_some() {
            interrupt_at("draft");
        } else if crate::server::operation_is("create_rough_cut") {
            interrupt_at("rough-cut");
        }
        self.materialize(&k).context("版本已提交，工程文件待恢复")?;
        self.notify("films", json!(k));
        Ok(f)
    }
    fn check_references(&self, f: &V) -> Result<()> {
        let mut assets = HashMap::new();
        for item in f.arr("items").iter().filter(|i| i["kind"] != "text") {
            let key = item.field("asset")?;
            if !assets.contains_key(key) {
                assets.insert(key, self.any_asset(key)?);
            }
            studio::validate_reference(item, &assets[key])?;
        }
        Ok(())
    }
    pub fn check_sources(&self, f: &V, deep: bool, c: &Cancel) -> Result<()> {
        let mut seen = BTreeSet::new();
        for i in f.arr("items") {
            if i["kind"] == "text" {
                continue;
            }
            let a = self.asset(i.s("asset"))?;
            studio::validate_source(i, &a)?;
            if seen.insert(i.s("asset")) {
                if deep {
                    self.verified(&a, c)?;
                } else {
                    self.live(&a)?;
                }
            }
        }
        Ok(())
    }
    pub fn studio_action(self: &Arc<Self>, method: &str, a: &V) -> Result<V> {
        ensure!(
            !self.jobs.maintenance()
                || matches!(
                    method,
                    "list_films"
                        | "list"
                        | "open_film"
                        | "open"
                        | "history"
                        | "cards"
                        | "insight"
                        | "gpu"
                ),
            "正在维护工作区"
        );
        match method {
            "list" if a.b("grid") => self.list_cards(true),
            "list_films" | "list" => self.film_cards(),
            "open_film" | "open" => self.film(a.s("id")),
            "history" => Ok(json!(self.history(a.s("id"))?)),
            "create_rough_cut" | "create" => self.commit_film(
                &a["film"],
                true,
                true,
                method == "create" && a.b("recover"),
                None,
            ),
            "save" => Ok(fields(
                &self.commit_film(&a["film"], false, a.b("checkpoint"), false, None)?,
                &["revision", "updated"],
            )),
            "copy" => {
                let k = id(a.s("id"))?;
                let mut src = if let Some(key) = a["version"].as_str() {
                    ensure!(history_path(key), "历史版本无效");
                    let entry = self
                        .history(k)?
                        .into_iter()
                        .find(|h| h["file"] == key)
                        .context("历史已清理")?;
                    self.one(
                        "SELECT data FROM film_versions WHERE film=? AND revision=?",
                        params![k, entry.n("revision", 0)],
                    )?
                } else {
                    self.film(k)?
                };
                src["name"] = json!(text(a.s("name"), 80)?);
                self.commit_film(&src, true, true, true, None)
            }
            "archive" => {
                let _guard = lock(&self.edit);
                let k = id(a.s("id"))?;
                if self.is_pending(k)? {
                    let _publishing = self.publish_films();
                    self.materialize(k)?;
                }
                let current = self.film(k)?;
                let file = self.film_path(k, ".archived")?;
                let hide = a["hide"].as_bool().context("归档参数无效")?;
                if hide == file.try_exists()? {
                    return Ok(json!(true));
                }
                let marker = if hide {
                    json!({"at":now()})
                } else {
                    read_json(&file)?
                };
                let _publishing = self.publish_films();
                {
                    let mut db = lock(&self.db);
                    let tx = db.transaction()?;
                    ensure!(
                        tx.execute(
                            "UPDATE film_catalog SET archived=? WHERE id=? AND archived<>?",
                            params![hide, k, hide]
                        )? == 1,
                        "归档状态已改变"
                    );
                    plan(
                        &tx,
                        k,
                        current.n("revision", 0),
                        json!({"archive":hide,"marker":marker}),
                    )?;
                    tx.commit()?;
                }
                interrupt_at("film-archive");
                #[cfg(feature = "fault-injection")]
                hold_at("film-archive", &Cancel::new())?;
                self.materialize(k).context("归档状态已保存，标记待恢复")?;
                self.notify("films", json!(k));
                Ok(json!(true))
            }
            "pack" | "unpack" => {
                let mut input = json!({"folder":a.field("folder")?});
                if method == "pack" {
                    input["film"] = self.film(a.s("id"))?;
                }
                Ok(self
                    .enqueue(
                        method,
                        vec![(
                            if method == "pack" {
                                "打包工程"
                            } else {
                                "导入工程"
                            }
                            .into(),
                            input,
                        )],
                        a,
                    )?
                    .remove(0))
            }
            "record" => self.record(a),
            "batch" => self.batch(&a["spec"], a),
            "render" | "export_film" => {
                let multiple = method == "render";
                let rows = if multiple {
                    a.arr("rows")
                } else {
                    std::slice::from_ref(a)
                };
                ensure!((1..=50).contains(&rows.len()), "每批最多 50 个工程");
                let mut inputs = vec![];
                for row in rows {
                    let f = self.film(row.s("id"))?;
                    ensure!(
                        row["revision"] == f["revision"],
                        "工程版本已变化，请核对后导出"
                    );
                    let settings = studio::settings(&f, &row["settings"])?;
                    inputs.push((
                        settings.s("name").into(),
                        json!({"film":f,"settings":settings,"folder":a["folder"]}),
                    ));
                }
                let mut jobs = self.enqueue("render", inputs, a)?;
                Ok(if multiple {
                    V::Array(jobs)
                } else {
                    jobs.remove(0)
                })
            }
            "gpu" => self.detect_gpu(a.b("force"), &Cancel::new()),
            "sound" => self.sound(a),
            "scrub" | "monitor" => self.monitor(method, a),
            "search" => self.analysis_action("semantic_search", a),
            "plan" => self.analysis_action("plan_video", &a["brief"]),
            "cards" | "insight" | "clear" => self.analysis_action(method, a),
            _ => bail!("未知工程命令 {method}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_timestamps_follow_current_revisions_and_keep_damaged_entries() -> Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(include_str!("schema.sql"))?;
        db.execute_batch(
            "INSERT INTO film_catalog VALUES ('a',1,'[]',0),('b',1,'[]',0),('missing',1,'[]',0);
             INSERT INTO film_versions VALUES ('a',1,42,'{}',1),('b',1,42,'{}',1);",
        )?;
        let rows = catalog_by_commit(&db)?;
        assert_eq!(rows[0]["id"], "b");
        assert_eq!(rows[1]["id"], "a");
        assert_eq!(rows[2]["id"], "missing");
        db.execute_batch(
            "INSERT INTO film_versions VALUES ('a',2,42,'{}',0);
             UPDATE film_catalog SET revision=2 WHERE id='a';",
        )?;
        let rows = catalog_by_commit(&db)?;
        assert_eq!(rows[0]["id"], "a");
        assert_eq!(rows[0]["revision"], 2);
        assert_eq!(rows.len(), 3);
        Ok(())
    }
}
