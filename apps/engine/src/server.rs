use crate::common::*;

use std::{
    env,
    io::{self, BufReader},
    os::unix::{
        fs::{FileTypeExt, MetadataExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    thread,
};
use tang_protocol::{self as wire, Request};
static SIGNAL: AtomicBool = AtomicBool::new(false);
extern "C" fn interrupt(_: libc::c_int) {
    SIGNAL.store(true, Ordering::Release)
}
struct Link(PathBuf, u64);
impl Drop for Link {
    fn drop(&mut self) {
        if fs::symlink_metadata(&self.0)
            .is_ok_and(|m| m.ino() == self.1 && m.file_type().is_socket())
        {
            let _ = fs::remove_file(&self.0);
        }
    }
}
pub fn run() -> Result<()> {
    unsafe {
        libc::umask(0o077);
    }
    let mut args = env::args().skip(1);
    let (mut path, mut socket, mut expected) = (None, None, None);
    let (mut init, mut managed, mut bili) = (false, false, false);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--workspace" | "-w" => path = Some(PathBuf::from(args.next().context("缺少工作区")?)),
            "--socket" => socket = Some(PathBuf::from(args.next().context("缺少套接字路径")?)),
            "--init" => init = true,
            "--managed" => managed = true,
            "--bili" => bili = true,
            "--expected" => expected = Some(args.next().context("缺少工作区编号")?),
            "--inference" => return crate::analysis::worker(),
            "--frames" => return crate::viewer::worker(),
            "--render" => return crate::render::worker(),
            "--upgrade-copy" => {
                let source = args.next().context("缺少旧工作区")?;
                let folder = args.next().context("缺少副本目标目录")?;
                let mode = args.next().context("请选择会话导入方式")?;
                ensure!(
                    matches!(mode.as_str(), "with-chat" | "skip-chat") && args.next().is_none(),
                    "导入参数无效"
                );
                let result = crate::upgrade::run(
                    Path::new(&source),
                    Path::new(&folder),
                    mode == "with-chat",
                )?;
                return wire::send(&mut io::stdout(), &result);
            }
            "--environment" => {
                let rt = crate::runtime::Runtime::new()?;
                let agent = crate::agent::Agent::default();
                return wire::send(
                    &mut io::stdout(),
                    &json!({"models":agent.models()?,"env":rt.state(),"logged":rt.logged(),
     "temporaryLogin":rt.temporary(),"chat":agent.state(),"version":VERSION,"sequence":0}),
                );
            }
            "--version" => {
                println!("{VERSION}");
                return Ok(());
            }
            _ => bail!("未知参数 {arg}"),
        }
    }
    let root = path.context("请指定 -w 工作区")?;
    let socket = socket.context("请指定 --socket")?;
    ensure!(
        socket.is_absolute() && socket.as_os_str().len() <= 104,
        "请使用简短的套接字绝对路径"
    );
    wire::private_dir(socket.parent().unwrap())?;
    let engine = Engine::open(&root, init, expected.as_deref(), None)?;
    if bili {
        engine.runtime.configure(&json!({"action":"enable"}))?;
    }
    if let Ok(m) = fs::symlink_metadata(&socket) {
        ensure!(
            m.file_type().is_socket() && m.uid() == unsafe { libc::geteuid() },
            "套接字地址已占用"
        );
        let safe = matches!(UnixStream::connect(&socket),Err(ref e)if e.kind()==io::ErrorKind::ConnectionRefused);
        ensure!(
            safe && fs::symlink_metadata(&socket)?.ino() == m.ino(),
            "本机服务仍在使用中"
        );
        fs::remove_file(&socket)?;
    }
    let listener = UnixListener::bind(&socket)?;
    let _link = Link(socket.clone(), fs::symlink_metadata(&socket)?.ino());
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;
    for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        unsafe {
            libc::signal(sig, interrupt as *const () as libc::sighandler_t);
        }
    }
    if !managed {
        let mut state = engine.info()?;
        state["methods"] = json!(wire::METHODS);
        wire::send(&mut io::stdout(), &json!({"event":"ready","data":state}))?;
    } else {
        // The original launcher may disappear; no console is needed after binding.
        use std::os::fd::AsRawFd;
        if let Ok(devnull) = File::options().write(true).open("/dev/null") {
            unsafe {
                libc::dup2(devnull.as_raw_fd(), 2);
            }
        }
    }
    let idle = env::var("TANG_IDLE_SECONDS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(60)
        .clamp(2, 3600);
    let mut last_check = Instant::now();
    while !engine.stopping.load(Ordering::Acquire) && !SIGNAL.load(Ordering::Acquire) {
        let mut events = libc::pollfd {
            fd: std::os::fd::AsRawFd::as_raw_fd(&listener),
            events: libc::POLLIN,
            revents: 0,
        };
        if unsafe { libc::poll(&mut events, 1, 200) } > 0 {
            match listener.accept() {
                Ok((stream, _)) if engine.connected.load(Ordering::Acquire) < 64 => {
                    let e = engine.clone();
                    e.connected.fetch_add(1, Ordering::AcqRel);
                    e.updated.store(now(), Ordering::Release);
                    if thread::Builder::new()
                        .name("tang-ipc".into())
                        .spawn(move || {
                            struct Connected(Arc<Engine>);
                            impl Drop for Connected {
                                fn drop(&mut self) {
                                    self.0.updated.store(now(), Ordering::Release);
                                    self.0.connected.fetch_sub(1, Ordering::AcqRel);
                                }
                            }
                            let _pending = Connected(e.clone());
                            let _ = connection(stream, &e);
                        })
                        .is_err()
                    {
                        engine.connected.fetch_sub(1, Ordering::AcqRel);
                    }
                }
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e.into()),
            }
        }
        if last_check.elapsed() >= Duration::from_millis(700) {
            last_check = Instant::now();
            if engine.busy() {
                engine.updated.store(now(), Ordering::Release);
            } else if managed
                && engine.connected.load(Ordering::Acquire) == 0
                && now().saturating_sub(engine.updated.load(Ordering::Acquire)) > idle * 1000
            {
                break;
            }
            let _ = engine.flush_jobs();
            let _ = engine.flush_productions();
            if engine.verify().is_ok() {
                let _ = engine.check_files();
            }
        }
    }
    drop(listener);
    engine.stopping.store(true, Ordering::Release);
    engine.jobs.stop("", true, 3);
    for c in lock(&engine.sessions).values() {
        c.stop(3)
    }
    engine.agent.stop();
    engine.runtime.cancel();
    engine.runtime.models.stop();
    let start = Instant::now();
    while (engine.busy() || engine.connected.load(Ordering::Acquire) > 0)
        && start.elapsed() < Duration::from_secs(12)
    {
        thread::sleep(Duration::from_millis(30))
    }
    let _ = engine.flush_jobs();
    let _ = engine.flush_productions();
    Ok(())
}
fn connection(mut stream: UnixStream, e: &Arc<Engine>) -> Result<()> {
    wire::peer(&stream)?;
    stream.set_read_timeout(Some(Duration::from_secs(15)))?;
    stream.set_write_timeout(Some(Duration::from_secs(15)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    loop {
        let bytes = match wire::line(&mut reader, wire::MAX_INTERNAL) {
            Ok(Some(s)) => s,
            Ok(None) => break,
            Err(err) => {
                wire::send(&mut stream, &wire::reply(&V::Null, Err(err)))?;
                break;
            }
        };
        let mut request_id = V::Null;
        let mut wait = false;
        let parsed = serde_json::from_slice::<Request>(&bytes);
        let response = match parsed {
            Err(_) => Err(anyhow!("无法解析 JSON 请求")),
            Ok(req) => {
                request_id = req.id.clone();
                wait = req.wait;
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<V> {
                    req.check()?;
                    ensure!(
                        req.workspace.as_ref().is_none_or(|s| s == &e.key),
                        "当前工作区已经切换"
                    );
                    ensure!(
                        bytes.len() <= wire::MAX_REQUEST
                            || matches!(
                                req.method.as_str(),
                                "studio.save"
                                    | "studio.sound"
                                    | "studio.scrub"
                                    | "studio.monitor"
                                    | "studio.transcript"
                                    | "studio.previews"
                                    | "studio.create"
                                    | "create_rough_cut"
                            ),
                        "请求过大"
                    );
                    e.handle(&req)
                }))
                .unwrap_or_else(|_| Err(anyhow!("请求未能安全完成")))
            }
        };
        let mut response = wire::reply(&request_id, response);
        let v = &response["result"];
        let error = if wait && matches!(v.s("state"), "failed" | "error") {
            Some(v.name("error", v.name("message", "任务未完成")).to_string())
        } else if wait {
            v.as_array()
                .and_then(|rows| {
                    rows.iter()
                        .find(|j| matches!(j.s("state"), "error" | "interrupted" | "cancelled"))
                })
                .map(|j| j.name("message", "任务失败").to_owned())
        } else {
            None
        };
        if let Some(msg) = error {
            response["ok"] = json!(false);
            response["error"] = json!(msg)
        }
        wire::send_reply(&mut stream, &response)?;
        if e.stopping.load(Ordering::Acquire) {
            break;
        }
    }
    Ok(())
}
impl Engine {
    fn handle(self: &Arc<Self>, r: &Request) -> Result<V> {
        let method = r.method.trim_start_matches("video.");
        let params = &r.params;
        ensure!(
            !params
                .as_object()
                .is_some_and(|v| v.contains_key("session")),
            "不允许提供助手身份"
        );
        if method == "shutdown" {
            ensure!(
                params.b("interrupt") || !self.busy(),
                "有运行任务，请等待结束或明确中断"
            );
            self.stopping.store(true, Ordering::Release);
            return Ok(json!({"stopped":true}));
        }
        if method == "events" {
            return Ok(self.events(params["after"].as_u64().unwrap_or(0)));
        }
        if method == "methods" {
            return Ok(json!(wire::METHODS));
        }
        if method == "info" {
            return self.info();
        }
        ensure!(!self.stopping.load(Ordering::Acquire), "引擎即将停止");
        if matches!(method, "jobs.cancel" | "cancel_batch") && self.verify().is_err() {
            let key = id(params.name("id", params.s("batch")))?;
            if let Some(handle) = lock(&self.sessions).get(key) {
                handle.stop(2);
            }
            self.jobs.stop(key, false, 2);
            return Ok(json!({"cancelled":key,"offline":true}));
        }
        if method == "control_video"
            && matches!(params.s("action"), "pause" | "cancel")
            && self.verify().is_err()
        {
            let jobs = lock(&self.sessions);
            let handle = jobs
                .get(id(params.s("id"))?)
                .context("工作区离线，没有运行中的制作任务")?;
            handle.stop(if params["action"] == "pause" { 1 } else { 2 });
            return Ok(json!({"id":params["id"],"state":"pausing","offline":true}));
        }
        self.verify()?;
        self.flush_jobs()?;
        self.flush_productions()?;
        let result = if let Some(operation) = &r.operation {
            ensure!(
                matches!(
                    method,
                    "import_assets"
                        | "submit_download"
                        | "analyze_assets"
                        | "create_rough_cut"
                        | "export_film"
                        | "create_video"
                        | "control_video"
                        | "edit_video"
                        | "retry_task"
                        | "cancel_batch"
                ),
                "该命令不接受操作编号"
            );
            let digest = sha(serde_json::to_vec(&(method, params))?);
            let inserted = lock(&self.db).execute(
                "INSERT OR IGNORE INTO operations(operation,digest,created) VALUES(?,?,?)",
                params![operation, digest, now() as i64],
            )?;
            if inserted == 0 {
                let (prior, value, err): (String, Option<String>, Option<String>) = lock(&self.db)
                    .query_row(
                        "SELECT digest,reply,error FROM operations WHERE operation=?",
                        [operation],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                    )?;
                ensure!(digest == prior, "操作编号已用于不同的请求");
                if let Some(error) = err {
                    bail!("{error}")
                }
                parse(value.context("同一操作正在提交，请稍后按原编号查询")?)?
            } else {
                let response = with_operation(operation, method, || self.dispatch(method, params));
                self.verify()?;
                lock(&self.db).execute(
                    "UPDATE operations SET reply=?,error=? WHERE operation=?",
                    params![
                        response.as_ref().ok().map(|v| v.to_string()),
                        response.as_ref().err().map(|e| e.to_string()),
                        operation
                    ],
                )?;
                response?
            }
        } else {
            self.dispatch(method, params)?
        };
        if r.wait {
            self.wait_for(method, &result)
        } else {
            Ok(result)
        }
    }
    pub fn dispatch(self: &Arc<Self>, method: &str, a: &V) -> Result<V> {
        ensure!(a.is_object(), "请提供参数对象");
        let r = match method {
            "snapshot" => {
                // Replay changes that arrive while the snapshot is assembled,
                // including a job that finishes after we read the catalog.
                let sequence = self.stamp();
                let lib = self.snapshot(a)?;
                let env = self.runtime.state();
                let models = self.agent.models()?;
                let chat = self.agent.state();
                let busy = self.busy();
                json!({"lib":lib,"env":env,"chat":chat,"logged":self.runtime.logged(),"temporaryLogin":self.runtime.temporary(),"models":models,
      "busy":busy,"version":VERSION,"sequence":sequence,"problem":""})
            }
            "source.step" => self.adjacent(a)?,
            "review.compare" => self.compare_review(a)?,
            "studio.transcript" => self.transcript(a)?,
            "studio.exchange" => self.exchange(a)?,
            "clip.check" => self.copy_eligibility(a)?,
            "studio.previews" => self.monitor("previews", a)?,
            "catalog.page" => self.catalog_page(a)?,
            "catalog.detail" => fields(
                &self.any_asset(a.s("id"))?,
                &["id", "description", "comments"],
            ),
            "task_status" | "jobs.retry" | "retry_task" | "cancel_batch" | "jobs.clear"
            | "jobs.cancel" => self.task_action(method, a)?,
            "create_video" => self.create(a, None)?,
            "production_status" => self.detail(a.s("id"))?,
            "list_productions" => self.productions(a, None)?,
            "control_video" => self.control(a)?,
            "edit_video" => self.edit_video(a)?,
            "analyze_assets" | "semantic_search" | "plan_video" => {
                self.analysis_action(method, a)?
            }
            "create_rough_cut" | "export_film" | "open_film" | "list_films" => {
                self.studio_action(method, a)?
            }
            "models.discover" => self.agent.discover(a)?,
            "models" => {
                let r = self.agent.settings(a)?;
                self.notify("models", r.clone());
                r
            }
            "bili_search" => self.query(a, &Cancel::new())?,
            "inspect" => {
                self.connector(&json!({"op":"inspect","links":a["links"]}), &Cancel::new())?
            }
            "wave" | "file" | "proxy" | "edit" | "discard" | "location" => {
                self.media_action(method, a)?
            }
            m if m.starts_with("studio.") => self.studio_action(&m[7..], a)?,
            m if m.starts_with("pi.") || m.starts_with("agent.") => {
                self.agent_action(m.split_once('.').unwrap().1, a)?
            }
            "runtime.hardware" | "runtime.models" => self.runtime.models.inspect(method)?,
            m if m.starts_with("runtime.model.") => self.model_action(m, a)?,
            m if m.starts_with("runtime.") || m.starts_with("bili.") => {
                self.runtime_action(m, a)?
            }
            _ => self.catalog_action(method, a)?,
        };
        Ok(r)
    }
}
thread_local! {static PENDING:std::cell::RefCell<Option<(String,String)>>=const{std::cell::RefCell::new(None)};}
pub fn with_operation<T>(operation: &str, method: &str, run: impl FnOnce() -> T) -> T {
    let old = PENDING.replace(Some((operation.into(), method.into())));
    struct Pending(Option<(String, String)>);
    impl Drop for Pending {
        fn drop(&mut self) {
            PENDING.replace(self.0.take());
        }
    }
    let _reset = Pending(old);
    run()
}
pub fn operation_is(method: &str) -> bool {
    PENDING.with(|v| v.borrow().as_ref().is_some_and(|p| p.1 == method))
}
pub fn receipt(db: &rusqlite::Connection, response: &V) -> Result<()> {
    if let Some((k, _)) = PENDING.with(|x| x.borrow().clone()) {
        db.execute(
            "UPDATE operations SET reply=? WHERE operation=? AND reply IS NULL",
            params![response.to_string(), k],
        )?;
    }
    Ok(())
}
