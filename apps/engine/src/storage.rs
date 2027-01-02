use crate::common::*;
use crate::{agent::Agent, runtime::Runtime, task::Queue};
use rusqlite::{Connection, OpenFlags, Params};
use std::{
    collections::{HashMap, VecDeque},
    io::Write,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    sync::RwLock,
};

const SCHEMA: &str = include_str!("schema.sql");
pub type Key = (u64, u64);
fn identity(p: &Path) -> Result<Key> {
    let m = fs::symlink_metadata(p)?;
    ensure!(!m.is_symlink(), "拒绝符号链接");
    Ok((m.dev(), m.ino()))
}
struct Exclusive {
    _guard: File,
    path: PathBuf,
    key: String,
}
impl Exclusive {
    fn obtain(dir: &Path) -> Result<Self> {
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .custom_flags(libc::O_NOFOLLOW)
            .mode(0o600)
            .open(dir.join("engine.lock"))?;
        file.try_lock().context("工作区已由另一引擎占用")?;
        let path = dir.join("owner.json");
        if path.try_exists()? {
            let prev = read_json(&path)?;
            let pid = prev.range("pid", 0, 1, i32::MAX as i64)?;
            let active = unsafe { libc::kill(pid as i32, 0) } == 0
                || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH);
            ensure!(!active, "另一个棠剪实例正在使用工作区");
            fs::remove_file(&path)?;
        }
        let key = uid();
        let mut f = File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)?;
        let guard = Self {
            path,
            key,
            _guard: file,
        };
        f.write_all(
            serde_json::to_string(&json!({"pid":std::process::id(),"key":guard.key}))?.as_bytes(),
        )?;
        f.sync_all()?;
        Ok(guard)
    }
}
impl Drop for Exclusive {
    fn drop(&mut self) {
        if read_json(&self.path).is_ok_and(|v| v["key"] == self.key) {
            let _ = fs::remove_file(&self.path);
        }
    }
}
pub struct Engine {
    pub root: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
    pub key: String,
    pub db: Mutex<Connection>,
    identities: Vec<(PathBuf, Key)>,
    _owner: Exclusive,
    pub runtime: Runtime,
    pub jobs: Queue,
    pub agent: Agent,
    pub write: Mutex<()>,
    pub edit: Mutex<()>,
    pub film_publication: RwLock<()>,
    pub controls: Mutex<()>,
    pub stopping: AtomicBool,
    pub connected: AtomicU64,
    pub updated: AtomicU64,
    pub sessions: Mutex<HashMap<String, Cancel>>,
    pub changes: Mutex<HashMap<String, V>>,
    pub flow_changes: Mutex<HashMap<String, V>>,
    pub scan_pos: AtomicU64,
    pub legacy: Mutex<V>,
    pub disk_stats: Mutex<(u64, u64)>,
    pub catalog_totals: Mutex<(String, V)>,
    pub gpu: Mutex<Option<(PathBuf, V)>>,
    pub player: crate::viewer::Viewer,
    pub monitors: Mutex<HashMap<String, (String, Cancel)>>,
    events: Mutex<(u64, VecDeque<V>)>,
}
pub fn strings(db: &Connection, sql: &str, args: impl Params) -> Result<Vec<String>> {
    let mut st = db.prepare(sql)?;
    let list = st
        .query_map(args, |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(list)
}
pub fn records(db: &Connection, sql: &str, args: impl Params) -> Result<Vec<V>> {
    strings(db, sql, args)?.into_iter().map(parse).collect()
}
fn old_check(root: &Path, p: &Path, expected: Option<&str>) -> Result<u32> {
    let db = Connection::open_with_flags(
        p,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    db.execute_batch("PRAGMA trusted_schema=OFF;")?;
    let version: u32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    ensure!(
        matches!(version, 2..=4),
        "不支持工作区格式 {version}。当前版本可打开格式 4，格式 2、3 可导入副本"
    );
    if matches!(version, 2 | 3) {
        // Do not let CREATE TABLE IF NOT EXISTS silently turn a damaged legacy
        // catalog into an empty library. Format 2 predates the shot index.
        for sql in [
            "SELECT id,file,origin,sha,created,trashed,data FROM assets",
            "SELECT id,name FROM projects",
            "SELECT project,asset FROM uses",
            "SELECT id,created,data,input FROM jobs",
            "SELECT asset,data,summary FROM insights",
            "SELECT id,revision,history,archived FROM film_catalog",
        ] {
            db.prepare(sql)
                .with_context(|| format!("格式 {version} 工作区索引不完整"))?;
        }
    }
    let found: String = db.query_row("SELECT value FROM info WHERE key='id'", [], |r| r.get(0))?;
    ensure!(
        valid_id(&found) && expected.is_none_or(|v| v == found),
        "工作区身份与上次不同"
    );
    for k in [RAW, CLIP] {
        ensure!(inside(root, k)?.is_dir(), "双库目录未连接，已停止写入");
    }
    if !inside(root, "projects")?.is_dir() {
        ensure!(
            db.query_row("SELECT count(*) FROM film_catalog", [], |r| r
                .get::<_, i64>(0))?
                == 0,
            "工程目录缺失，请核对原盘"
        )
    }
    Ok(version)
}
impl Engine {
    pub fn open(
        root: &Path,
        init: bool,
        expected: Option<&str>,
        import_from: Option<u32>,
    ) -> Result<Arc<Self>> {
        ensure!(
            root.is_absolute() && root.parent().is_some(),
            "请选择工作区上级目录"
        );
        if init && expected.is_none() {
            mkdir(root)?;
        }
        let root = root.canonicalize()?;
        ensure!(root.parent().is_some(), "不能使用文件系统根目录");
        let data = inside(&root, DATA)?;
        let db_path = inside(&root, format!("{DATA}/index.sqlite"))?;
        let prior = if db_path.try_exists()? {
            if import_from.is_none() {
                let version = tang_protocol::workspace_header(&open_regular(&db_path)?)?;
                ensure!(
                    !matches!(version, 2 | 3),
                    "检测到格式 {version}，请使用「导入旧版副本」或 upgrade_copy"
                );
                // A newly created format 4 index can still have version 0 in
                // the main file until its first WAL checkpoint.
                ensure!(
                    matches!(version, 0 | 4),
                    "不支持工作区格式 {version}。当前版本可打开格式 4，格式 2、3 可导入副本"
                );
            }
            let v = old_check(&root, &db_path, expected)?;
            ensure!(
                match import_from {
                    Some(from) => matches!(from, 2 | 3) && v == from,
                    None => v == 4,
                },
                "工作区格式不符。请使用「导入旧版副本」或 upgrade_copy，原目录保持不动"
            );
            v
        } else {
            ensure!(
                init && expected.is_none() && import_from.is_none(),
                "工作区未连接，首次使用请显式 --init"
            );
            0
        };
        mkdir(&data)?;
        let owner = Exclusive::obtain(&data)?;
        let dirs = [
            RAW,
            CLIP,
            DATA,
            ".tang-workspace/trash",
            ".tang-workspace/backups",
            "projects",
            "exports",
            "exports/审片",
        ];
        let mut identities = vec![(root.clone(), identity(&root)?)];
        for folder in dirs {
            let dir = inside(&root, folder)?;
            mkdir(&dir)?;
            identities.push((dir.clone(), identity(&dir)?));
        }
        let mut db = Connection::open_with_flags(
            &db_path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        // A 512-float embedding fits on the leaf page with its shot metadata.
        // Existing indexes (including upgraded copies) keep their original format.
        if prior == 0 {
            db.execute_batch("PRAGMA page_size=16384;")?;
        }
        db.busy_timeout(Duration::from_secs(4))?;
        db.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;",
        )?;
        if import_from.is_some() {
            let backup = data
                .join("backups")
                .join(format!("before-native-{}.sqlite", uid()));
            db.execute("VACUUM INTO ?1", [backup.to_str().context("目录编码无效")?])?;
            ensure!(
                Connection::open(&backup)?
                    .query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))?
                    == "ok",
                "旧版索引副本验证失败"
            );
        }
        db.execute_batch("PRAGMA journal_mode=WAL;PRAGMA synchronous=FULL;")?;
        // Keep the checkpoint budget near 4 MiB regardless of the page size.
        let page: i64 = db.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        db.pragma_update(None, "wal_autocheckpoint", 4 * 1024 * 1024 / page)?;
        let tx = db.transaction()?;
        tx.execute_batch(SCHEMA)?;
        if import_from.is_some() {
            tx.execute_batch("INSERT OR REPLACE INTO info SELECT 'previousWorkspace',value FROM info WHERE key='id';")?;
            tx.execute("UPDATE info SET value=? WHERE key='id'", [uid()])?;
            crate::upgrade::archive_tasks(&tx)?;
        }
        tx.execute("INSERT OR IGNORE INTO info VALUES('id',?1)", [uid()])?;
        let key: String =
            tx.query_row("SELECT value FROM info WHERE key='id'", [], |r| r.get(0))?;
        id(&key)?;
        ensure!(expected.is_none_or(|v| v == key), "工作区身份不符");
        tx.execute(
            "INSERT OR REPLACE INTO info VALUES('appVersion',?1)",
            [VERSION],
        )?;
        // No interrupted job, tool approval, or downloaded file is replayed on login.
        tx.execute_batch("UPDATE jobs SET data=json_set(data,'$.state','interrupted','$.stage','上次任务中断') WHERE json_extract(data,'$.state') IN ('queued','running');
    UPDATE productions SET state='interrupted',data=json_set(data,'$.state','interrupted','$.error','上次制作中断，请核对后继续'),summary=json_set(summary,'$.state','interrupted','$.error','上次制作中断，请核对后继续') WHERE state IN ('running','queued','pausing');
    UPDATE operations SET error='上次提交在回执写入前中断，请核对现有任务' WHERE reply IS NULL AND error IS NULL;
    DELETE FROM asset_changes WHERE seq<(SELECT max(seq)-5000 FROM asset_changes);")?;
        tx.commit()?;
        for p in [db_path, data.join("owner.json"), data.join("engine.lock")] {
            identities.push((p.clone(), identity(&p)?))
        }
        let cache = inside(&data, "cache")?;
        mkdir(&cache)?;
        identities.push((cache.clone(), identity(&cache)?));
        let runtime = Runtime::new()?;
        let agent = Agent::new(&db, &key)?;
        let e = Arc::new(Self {
            root,
            data,
            cache,
            key,
            db: Mutex::new(db),
            identities,
            _owner: owner,
            runtime,
            jobs: Queue::default(),
            agent,
            write: Mutex::new(()),
            edit: Mutex::new(()),
            film_publication: RwLock::new(()),
            controls: Mutex::new(()),
            stopping: AtomicBool::new(false),
            connected: AtomicU64::new(0),
            updated: AtomicU64::new(now()),
            sessions: Mutex::new(HashMap::new()),
            changes: Mutex::new(HashMap::new()),
            events: Mutex::new((now() * 1000, VecDeque::new())),
            flow_changes: Mutex::new(HashMap::new()),
            gpu: Mutex::new(None),
            monitors: Default::default(),
            player: crate::viewer::Viewer::new()?,
            scan_pos: AtomicU64::new(0),
            legacy: Mutex::new(V::Null),
            disk_stats: Mutex::new((0, 0)),
            catalog_totals: Mutex::new((String::new(), V::Null)),
        });
        e.recover_moves()?;
        for rel in [
            RAW,
            CLIP,
            "exports",
            "exports/审片",
            ".tang-workspace/cache",
        ] {
            Stage::recover(&e.path(rel)?, &e.key)?;
        }
        Stage::recover(&inside(&e.cache, "segments")?, "segments")?;
        e.recover_reviews()?;
        e.restore_films()?;
        Ok(e)
    }
    pub fn verify(&self) -> Result<()> {
        for (p, expected) in &self.identities {
            ensure!(
                identity(p).ok().as_ref() == Some(expected),
                "工作区未连接或已被替换，请接回原盘"
            );
        }
        Ok(())
    }
    pub fn path(&self, rel: impl AsRef<Path>) -> Result<PathBuf> {
        self.verify()?;
        inside(&self.root, rel)
    }
    pub fn stamp(&self) -> u64 {
        lock(&self.events).0
    }
    pub fn notify(&self, kind: &str, data: V) {
        let mut list = lock(&self.events);
        list.0 += 1;
        let n = list.0;
        let item = if serde_json::to_vec(&data).is_ok_and(|v| v.len() <= 16384) {
            json!({"sequence":n,"event":kind,"data":data})
        } else {
            json!({"sequence":n,"event":"refresh"})
        };
        list.1.push_back(item);
        if list.1.len() > 256 {
            list.1.pop_front();
        }
    }
    pub fn refresh(&self) {
        self.notify("refresh", V::Null)
    }
    pub fn events(&self, after: u64) -> V {
        let (n, es) = &*lock(&self.events);
        let lost = after > *n || after.saturating_add(es.len() as u64) < *n;
        let events: Vec<_> = es
            .iter()
            .filter(|v| v["sequence"].as_u64().unwrap_or(0) > after)
            .collect();
        json!({"sequence":n,"reset":lost,"events":events})
    }
    pub fn busy(&self) -> bool {
        self.jobs.busy()
            || !lock(&self.sessions).is_empty()
            || self.agent.busy()
            || self.runtime.busy()
    }
    pub fn info(&self) -> Result<V> {
        self.verify()?;
        let busy = self.busy();
        let resources = self.jobs.stats();
        let cnt: i64 =
            lock(&self.db).query_row("SELECT count(*) FROM assets WHERE trashed=0", [], |r| {
                r.get(0)
            })?;
        Ok(
            json!({"protocol":tang_protocol::WIRE,"version":VERSION,"root":self.root,"workspace":self.key,
   "busy":busy,"assets":cnt,"bili":self.runtime.bili(),"resources":resources,"pid":std::process::id(),
   "sequence":self.stamp(),"engine":"rust","schema":4,"analysisVersions":crate::analysis::cache_versions(&self.runtime)}),
        )
    }
    pub fn list(&self, sql: &str, args: impl Params) -> Result<Vec<V>> {
        self.verify()?;
        records(&lock(&self.db), sql, args)
    }
    pub fn one(&self, sql: &str, args: impl Params) -> Result<V> {
        self.verify()?;
        let s = lock(&self.db)
            .query_row(sql, args, |row| row.get::<_, String>(0))
            .optional()?
            .context("未找到记录")?;
        parse(s)
    }
}
