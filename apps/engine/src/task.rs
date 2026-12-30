//! Small fixed set of resource lanes. Task data is durable before dispatch.
//! The worker owns an attempt-specific cancellation handle and an RAII permit.
use crate::common::*;
use std::{
    collections::{HashMap, VecDeque},
    sync::Condvar,
    thread,
};
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    Network,
    Copy,
    Analyze,
    Encode,
    Preview,
    Thumbnail,
    Scrub,
    Monitor,
    Maintenance,
}
impl Lane {
    pub fn for_kind(k: &str) -> Self {
        match k {
            "download" => Self::Network,
            "analysis" => Self::Analyze,
            "import" => Self::Copy,
            "compare" | "proxy" => Self::Preview,
            "backup" | "migration" | "scan" | "pack" | "unpack" => Self::Maintenance,
            _ => Self::Encode,
        }
    }
}
fn resources() -> (usize, u64, usize) {
    let cpus = thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1);
    let mut mem = fs::read_to_string("/proc/meminfo")
        .unwrap_or_default()
        .lines()
        .find_map(|s| {
            s.strip_prefix("MemAvailable:")?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
        .unwrap_or(0)
        / 1024;
    let cg = |p: &str| {
        fs::read_to_string(Path::new("/sys/fs/cgroup").join(p))
            .ok()?
            .trim()
            .parse::<u64>()
            .ok()
    };
    if let (Some(mx), Some(used)) = (cg("memory.max"), cg("memory.current")) {
        mem = mem.min(mx.saturating_sub(used) / 1048576)
    }
    (cpus, mem, if cpus >= 6 && mem >= 3072 { 2 } else { 1 })
}
#[derive(Default)]
struct State {
    exclusive: Option<Cancel>,
    active: Vec<Lane>,
    pending: VecDeque<(u64, Lane)>,
    counter: u64,
    workers: HashMap<String, (String, Cancel)>,
}
#[derive(Default)]
pub struct Queue {
    state: Mutex<State>,
    changed: Condvar,
}
pub struct Slot<'a>(&'a Queue, Lane);
impl Drop for Slot<'_> {
    fn drop(&mut self) {
        let mut s = lock(&self.0.state);
        s.active.retain(|v| *v != self.1);
        if self.1 == Lane::Maintenance {
            s.exclusive = None;
        }
        self.0.changed.notify_all()
    }
}
fn may_start(active: &[Lane], kind: Lane, slots: usize) -> bool {
    if active.contains(&Lane::Maintenance) || active.contains(&kind) {
        return false;
    }
    if kind == Lane::Maintenance {
        return active.is_empty();
    }
    let encoding = |k: &Lane| matches!(k, Lane::Encode | Lane::Preview | Lane::Monitor);
    if encoding(&kind) && active.iter().any(encoding) {
        return false;
    }
    let heavy = |k: &&Lane| encoding(k) || **k == Lane::Analyze;
    !heavy(&&kind) || active.iter().filter(heavy).count() < slots
}
impl Queue {
    pub fn busy(&self) -> bool {
        let s = lock(&self.state);
        !s.active.is_empty() || !s.pending.is_empty() || !s.workers.is_empty()
    }
    pub fn maintenance(&self) -> bool {
        let s = lock(&self.state);
        s.active.contains(&Lane::Maintenance) || s.pending.iter().any(|x| x.1 == Lane::Maintenance)
    }
    pub fn stats(&self) -> V {
        let (n, m, h) = resources();
        let s = lock(&self.state);
        json!({"cpus":n,"availableMiB":m,"heavySlots":h,"queued":s.pending.len(),"active":s.active.len()})
    }
    pub fn try_exclusive(&self, c: &Cancel) -> Result<Slot<'_>> {
        let mut state = lock(&self.state);
        ensure!(
            state.active.is_empty() && state.pending.is_empty() && state.workers.is_empty(),
            "有任务在使用素材，请等待任务结束"
        );
        state.active.push(Lane::Maintenance);
        state.exclusive = Some(c.clone());
        Ok(Slot(self, Lane::Maintenance))
    }
    pub fn enter(&self, k: Lane, c: &Cancel) -> Result<Slot<'_>> {
        let mut s = lock(&self.state);
        s.counter += 1;
        let ticket = s.counter;
        s.pending.push_back((ticket, k));
        loop {
            if let Err(e) = c.check() {
                s.pending.retain(|x| x.0 != ticket);
                self.changed.notify_all();
                return Err(e);
            }
            let pos = s.pending.iter().position(|x| x.0 == ticket).unwrap();
            let prior = s.pending.iter().take(pos);
            let blocked = prior
                .clone()
                .any(|(_, l)| *l == Lane::Maintenance || *l == k || k == Lane::Maintenance)
                || k == Lane::Encode
                    && s.pending
                        .iter()
                        .take_while(|x| x.1 != Lane::Maintenance)
                        .any(|x| matches!(x.1, Lane::Preview | Lane::Monitor));
            if !blocked && may_start(&s.active, k, resources().2) {
                s.pending.remove(pos);
                s.active.push(k);
                return Ok(Slot(self, k));
            }
            s = self
                .changed
                .wait_timeout(s, Duration::from_millis(180))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
    pub fn stop(&self, k: &str, all: bool, why: u8) {
        let s = lock(&self.state);
        if all {
            if let Some(handle) = s.exclusive.as_ref() {
                handle.stop(why)
            }
        }
        for (id, (batch, c)) in &s.workers {
            if all || id == k || batch == k {
                c.stop(why)
            }
        }
        self.changed.notify_all();
    }
}
pub fn underway(state: &str) -> bool {
    matches!(state, "queued" | "running" | "pausing")
}

impl Engine {
    pub fn job(&self, key: &str) -> Result<V> {
        self.one("SELECT data FROM jobs WHERE id=?", [id(key)?])
    }
    pub fn jobs_list(&self) -> Result<Vec<V>> {
        self.list(
            "SELECT data FROM jobs ORDER BY created DESC,rowid DESC LIMIT 1000",
            [],
        )
    }
    pub fn write_job(&self, job: &V) -> Result<()> {
        self.verify()?;
        ensure!(
            lock(&self.db).execute(
                "UPDATE jobs SET data=?1 WHERE id=?2",
                params![job.to_string(), job.s("id")]
            )? == 1,
            "任务记录缺失"
        );
        self.notify("job", job.clone());
        Ok(())
    }
    pub fn report(&self, key: &str, stage: &str, progress: i64) -> Result<()> {
        let mut job = self.job(key)?;
        if underway(job.s("state")) {
            merge(
                &mut job,
                json!({"stage":stage,"progress":progress.clamp(0,99)}),
            );
            self.write_job(&job)?;
        }
        Ok(())
    }
    pub fn enqueue(
        self: &Arc<Self>,
        kind: &str,
        mut inputs: Vec<(String, V)>,
        meta: &V,
    ) -> Result<Vec<V>> {
        ensure!(!self.stopping.load(Ordering::Acquire), "引擎正在停止");
        ensure!((1..=500).contains(&inputs.len()), "请选择 1 至 500 项");
        ensure!(!self.jobs.maintenance(), "正在维护工作区");
        if Lane::for_kind(kind) == Lane::Maintenance {
            ensure!(!self.busy(), "请等待当前任务结束")
        }
        self.verify()?;
        if matches!(kind, "render" | "download" | "pack" | "backup") {
            for (_, input) in &mut inputs {
                self.pin_destination(input)?;
            }
        }
        let batch = uid();
        let mut entries = Vec::new();
        {
            let mut st = lock(&self.jobs.state);
            ensure!(
                !st.active.contains(&Lane::Maintenance)
                    && !st.pending.iter().any(|v| v.1 == Lane::Maintenance),
                "正在维护工作区"
            );
            ensure!(st.workers.len() + inputs.len() <= 1500, "任务队列已满");
            let mut db = lock(&self.db);
            let tx = db.transaction()?;
            for (name, input) in inputs {
                let key = uid();
                let mut job = json!({"id":key,"batch":batch,"kind":kind,"name":name,"created":now(),"stage":"正在排队","state":"queued","progress":0});
                merge(&mut job, fields(meta, &["project", "session"]));
                merge(&mut job, fields(&input, &["url"]));
                tx.execute(
                    "INSERT INTO jobs(id,created,data,input) VALUES(?,?,?,?)",
                    params![
                        key,
                        job["created"].as_i64(),
                        job.to_string(),
                        input.to_string()
                    ],
                )?;
                entries.push((job, input, Cancel::new()));
            }
            let response = if entries.len() == 1
                && (crate::server::operation_is("retry_task")
                    || matches!(
                        kind,
                        "render"
                            | "backup"
                            | "migration"
                            | "scan"
                            | "proxy"
                            | "export"
                            | "compare"
                            | "pack"
                            | "unpack"
                    )) {
                entries[0].0.clone()
            } else {
                V::Array(entries.iter().map(|(j, _, _)| j.clone()).collect())
            };
            crate::server::receipt(&tx, &response)?;
            tx.commit()?;
            for (job, _, stop) in &entries {
                st.workers
                    .insert(job.s("id").to_string(), (batch.clone(), stop.clone()));
                self.notify("job", job.clone())
            }
        }
        let result = entries
            .iter()
            .map(|(j, _, _)| j.clone())
            .collect::<Vec<_>>();
        let e = self.clone();
        let fail=thread::Builder::new().name(format!("job-{kind}")).spawn(move||{
   let mut limited=false;
   for (mut job,input,stop) in entries{
    let key=job.s("id").to_owned();
    let skipped=limited;
    let r=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||->Result<V>{
     ensure!(!limited,"站点限流，已停止本批任务");
     let _permit=e.jobs.enter(Lane::for_kind(job.s("kind")),&stop)?;
     stop.check()?;
     merge(&mut job,json!({"state":"running","stage":"准备中"}));
     e.write_job(&job)?;
     e.execute(&job,&input,&stop)
    })).unwrap_or_else(|_|Err(anyhow!("工作进程异常，请核对输入")));
    match r{
     Ok(extra)=>{merge(&mut job,json!({"state":"done","stage":"完成","progress":100}));merge(&mut job,extra);}
     Err(err)=>{
      let msg=format!("{err:#}");
      limited|=job["kind"]=="download"&&msg.contains("限流");
      let state=if skipped{"cancelled"}else{match stop.reason(){2=>"cancelled",3=>"interrupted",_=>"error"}};
      merge(&mut job,json!({"state":state,"stage":if state=="cancelled"{"已取消"}else{"未完成"},"message":msg}));
     }
    }
    if let Err(err)=e.write_job(&job){lock(&e.changes).insert(key.clone(),job);e.notify("warning",json!(err.to_string()));}
    lock(&e.jobs.state).workers.remove(&key);
    e.jobs.changed.notify_all();
    e.refresh()
   }
  });
        if let Err(err) = fail {
            for j in &result {
                lock(&self.jobs.state).workers.remove(j.s("id"));
                let mut r = j.clone();
                r["state"] = json!("error");
                self.write_job(&r)?;
            }
            bail!("后台线程不可用 {err}")
        }
        Ok(result)
    }
    fn execute(&self, job: &V, input: &V, stop: &Cancel) -> Result<V> {
        match job.s("kind") {
            "download" => self.download(input, stop),
            "import" => self.import_file(Path::new(input.field("file")?), input, stop),
            "scan" | "migration" | "backup" | "pack" | "unpack" => {
                self.maintenance(job, input, stop)
            }
            "proxy" | "compare" | "export" => self.media_task(job, input, stop),
            "analysis" => self.analyze(input.field("asset")?, input, stop),
            "render" => self.export_film(input, stop),
            "batch" => self.batch_task(job, input, stop),
            _ => bail!("未知任务类型"),
        }
    }
    pub fn task_action(self: &Arc<Self>, method: &str, a: &V) -> Result<V> {
        match method {
            "task_status" => {
                if let Some(k) = a["id"].as_str() {
                    return Ok(json!([self.job(k)?]));
                }
                let n = a.range("limit", 100, 1, 500)? as usize;
                let mut jobs = self.jobs_list()?;
                jobs.retain(|j| a.s("batch").is_empty() || a["batch"] == j["batch"]);
                jobs.truncate(n);
                Ok(json!(jobs))
            }
            "cancel_batch" | "jobs.cancel" => {
                let k = id(a.name("id", a.s("batch")))?;
                if self.production(k).is_ok() {
                    return self.control(&json!({"action":"cancel","id":k}));
                }
                if let Ok(j) = self.job(k) {
                    if let Some(parent) = j["workflow"].as_str() {
                        return self.control(&json!({"action":"pause","id":parent}));
                    }
                }
                self.jobs.stop(k, false, 2);
                Ok(json!({"cancelled":k}))
            }
            "jobs.retry" | "retry_task" => {
                let job = self.job(a.s("id"))?;
                ensure!(!job.b("archivedSource"), "旧版记录只读，请新建任务");
                ensure!(
                    matches!(job.s("state"), "error" | "interrupted" | "cancelled")
                        && !job["workflow"].is_string(),
                    "不可单独重试该任务"
                );
                let input = self.one("SELECT input FROM jobs WHERE id=?", [a.s("id")])?;
                Ok(self
                    .enqueue(job.s("kind"), vec![(job.s("name").into(), input)], &job)?
                    .remove(0))
            }
            "jobs.clear" => {
                let ids=crate::storage::strings(&lock(&self.db),"SELECT id FROM jobs WHERE json_extract(data,'$.kind')='compare' AND json_extract(data,'$.state') NOT IN ('running','queued')",[])?;
                for k in ids {
                    self.discard_review(&k)?;
                }
                lock(&self.db).execute("DELETE FROM jobs WHERE json_extract(data,'$.state') NOT IN ('running','queued')",[])?;
                self.refresh();
                Ok(json!(true))
            }
            _ => bail!("未知任务命令"),
        }
    }
    pub fn wait_for(&self, method: &str, r: &V) -> Result<V> {
        if matches!(
            method,
            "control_video" | "create_video" | "edit_video" | "production_status"
        ) {
            loop {
                let d = self.detail(r.field("id")?)?;
                if !underway(d.s("state")) && !lock(&self.sessions).contains_key(r.s("id")) {
                    return Ok(d);
                }
                thread::sleep(Duration::from_millis(40));
            }
        }
        if !matches!(
            method,
            "import_assets"
                | "analyze_assets"
                | "submit_download"
                | "export_film"
                | "retry_task"
                | "studio.batch"
                | "studio.render"
                | "scan"
                | "backup"
                | "migration"
                | "studio.pack"
                | "studio.unpack"
                | "proxy"
                | "edit"
                | "download"
                | "import"
        ) {
            return Ok(r.clone());
        }
        let mut jobs = vec![];
        for j in r
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(std::slice::from_ref(r))
        {
            let key = j.field("id")?;
            let mut state = lock(&self.jobs.state);
            while state.workers.contains_key(key) {
                state = self
                    .jobs
                    .changed
                    .wait_timeout(state, Duration::from_millis(250))
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
            drop(state);
            jobs.push(self.job(key)?);
        }
        Ok(if r.is_array() {
            V::Array(jobs)
        } else {
            jobs.remove(0)
        })
    }
    pub fn flush_jobs(&self) -> Result<()> {
        let mut m = lock(&self.changes);
        for k in m.keys().cloned().collect::<Vec<_>>() {
            self.write_job(&m[&k])?;
            m.remove(&k);
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resource_lanes() {
        assert!(!may_start(&[Lane::Analyze], Lane::Encode, 1));
        assert!(may_start(&[Lane::Analyze], Lane::Encode, 2));
        assert!(may_start(&[Lane::Network], Lane::Analyze, 1));
        assert!(!may_start(&[Lane::Maintenance], Lane::Network, 2));
        assert!(!may_start(&[Lane::Preview], Lane::Encode, 2));
    }
}
