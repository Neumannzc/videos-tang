mod files;
mod media;
mod monitor;
mod routes;
use anyhow::{bail, ensure, Context, Result};
use files::{regular, Recording};
use serde_json::{json, Value as V};
use std::{
    collections::HashMap,
    env,
    fs::{self, File},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};
use tang_protocol::{uid, Client};
use tauri::{Emitter, Manager, WebviewWindow as Window};
type Reply<T> = std::result::Result<T, String>;
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn legacy_format(prefs: &V) -> Option<u32> {
    let root = Path::new(prefs["workspace"].as_str()?);
    let data = root.join(".tang-workspace");
    if !root.is_absolute() || !data.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let index = regular(&data.join("index.sqlite")).ok()?;
    tang_protocol::workspace_header(&index)
        .ok()
        .filter(|v| matches!(v, 2 | 3))
}
fn get<'a>(v: &'a V, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn valid_id(k: &str) -> bool {
    k.len() == 32
        && k.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
fn notify(w: &Window, event: &str, data: V) {
    let _ = w.emit("tang-event", json!({"event":event,"data":data}));
}
fn restricted(win: &Window) -> Result<()> {
    let u = win.url()?;
    ensure!(
        win.label() == "main"
            && u.scheme() == "tauri"
            && u.host_str() == Some("localhost")
            && matches!(u.path(), "/" | "/index.html"),
        "仅允许本地工作台操作"
    );
    Ok(())
}
struct Connection {
    client: Client,
    nonce: String,
}
struct Destination {
    path: PathBuf,
    render: bool,
    at: Instant,
    scope: String,
}
// Keep file imports out of the webview. Only the selected endpoint can use
// the last imported key, within this workspace and for a limited time.
struct ImportedKey {
    token: String,
    workspace: String,
    url: String,
    api: String,
    secret: String,
    at: Instant,
}
struct Take {
    audio: Recording,
    reference: Option<Recording>,
}
struct Desk {
    monitor: Mutex<Option<Arc<Mutex<monitor::Stream>>>>,
    imported_key: Mutex<Option<ImportedKey>>,
    settings: PathBuf,
    prefs: Mutex<V>,
    connection: Mutex<Option<Connection>>,
    initial: Mutex<bool>,
    init: bool,
    files: Mutex<Vec<PathBuf>>,
    destinations: Mutex<Vec<Destination>>,
    recordings: Mutex<HashMap<String, Take>>,
    microphone: Mutex<Option<Instant>>,
    zoom: Mutex<f64>,
    ready: AtomicBool,
    exit: Mutex<Option<(String, bool)>>,
    notice: Mutex<String>,
    suggested: PathBuf,
}
impl Desk {
    fn new() -> Result<Self> {
        let config = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| tang_protocol::home().join(".config"));
        let settings = config.join("tang-video/native-preferences.json");
        let mut prefs = json!({"theme":"system","confirmAI":false,"category":"我的片段","sub":"","shortcuts":true});
        let mut warning = String::new();
        if settings.is_file() {
            match files::read(&settings, 65536).and_then(|b| Ok(serde_json::from_slice::<V>(&b)?)) {
                Ok(v)
                    if v.is_object()
                        && matches!(get(&v, "theme"), "dark" | "light" | "system")
                        && v["confirmAI"].is_boolean()
                        && v["category"].is_string()
                        && v["sub"].is_string() =>
                {
                    prefs = v
                }
                _ => {
                    warning = "偏好文件损坏，已保留原件并使用默认设置".into();
                    fs::copy(
                        &settings,
                        settings.with_extension(format!("{}.broken", uid())),
                    )?;
                }
            }
        }
        let mut init = false;
        let mut args = env::args_os().skip(1);
        let mut items = vec![];
        while let Some(arg) = args.next() {
            if arg == "--init" {
                init = true;
            } else if arg == "--workspace" || arg == "-w" {
                let root = std::path::absolute(args.next().context("请指定工作区")?)?;
                if prefs["workspace"] != json!(root) {
                    prefs["workspaceId"] = V::Null;
                    prefs["lastProject"] = V::Null;
                }
                prefs["workspace"] = json!(root);
            } else {
                let file = std::path::absolute(arg)?;
                if files::media_file(&file) && regular(&file).is_ok() {
                    items.push(file);
                }
            }
        }
        let home = tang_protocol::home();
        let videos = gtk::glib::user_special_dir(gtk::glib::UserDirectory::Videos)
            .unwrap_or_else(|| home.join("Videos"));
        let suggested = videos.join("棠剪");
        if prefs["workspace"].is_null() && suggested.join(".tang-workspace/index.sqlite").is_file()
        {
            prefs["workspace"] = json!(suggested);
        }
        Ok(Self {
            settings,
            monitor: Default::default(),
            imported_key: Default::default(),
            prefs: Mutex::new(prefs),
            connection: Mutex::new(None),
            initial: Mutex::new(true),
            init,
            files: Mutex::new(items),
            destinations: Default::default(),
            recordings: Default::default(),
            microphone: Default::default(),
            zoom: Mutex::new(1.),
            ready: AtomicBool::new(false),
            exit: Default::default(),
            notice: Mutex::new(warning),
            suggested,
        })
    }
    fn update(&self, change: impl FnOnce(&mut V)) -> Result<V> {
        let mut current = lock(&self.prefs);
        let mut next = current.clone();
        change(&mut next);
        if *current != next || !self.settings.exists() {
            files::save(&self.settings, &serde_json::to_vec(&next)?, true)?;
            *current = next;
        }
        Ok(current.clone())
    }
    fn bind(&self, root: &Path, init: bool, expected: Option<&str>) -> Result<()> {
        let client = Client::launch(root, init, expected)?;
        self.update(|v| {
            if v["workspaceId"] != client.workspace {
                v["lastProject"] = V::Null;
            }
            v["workspace"] = json!(client.root);
            v["workspaceId"] = json!(client.workspace);
        })?;
        *lock(&self.connection) = Some(Connection {
            client,
            nonce: uid(),
        });
        lock(&self.destinations).clear();
        lock(&self.recordings).clear();
        lock(&self.monitor).take();
        Ok(())
    }
    fn client(&self) -> Result<Client> {
        lock(&self.connection)
            .as_ref()
            .map(|v| v.client.clone())
            .context("请先打开工作区")
    }
    fn nonce(&self) -> String {
        lock(&self.connection)
            .as_ref()
            .map(|v| v.nonce.clone())
            .unwrap_or_default()
    }
    fn bound(&self, nonce: &str) -> Result<Client> {
        lock(&self.connection)
            .as_ref()
            .filter(|v| v.nonce == nonce)
            .map(|v| v.client.clone())
            .context("工作区媒体授权已失效")
    }
    fn reconnect(&self, c: &Client) -> Result<()> {
        let _transition = lock(&self.initial);
        ensure!(self.client()?.workspace == c.workspace, "工作区已切换");
        if !c.socket.exists() || std::os::unix::net::UnixStream::connect(&c.socket).is_err() {
            let opened = Client::launch(&c.root, false, Some(&c.workspace))?;
            ensure!(opened.socket == c.socket, "引擎地址已改变");
        }
        Ok(())
    }
    fn snapshot(&self, w: &Window, a: &V) -> Result<V> {
        let mut problem = String::new();
        {
            let mut initial = lock(&self.initial);
            if *initial {
                *initial = false;
                let p = lock(&self.prefs).clone();
                if let Some(root) = p["workspace"].as_str() {
                    if let Err(err) =
                        self.bind(Path::new(root), self.init, p["workspaceId"].as_str())
                    {
                        problem = format!("{err:#}");
                    }
                }
            }
        }
        let scope = self.nonce();
        let mut value = V::Null;
        if let Ok(c) = self.client() {
            let args = json!({"token":a["token"],"summary":true});
            match c.call("snapshot", args.clone()).or_else(|_| {
                self.reconnect(&c)?;
                c.call("snapshot", args)
            }) {
                Ok(data) => value = data,
                Err(err) => problem = format!("{err:#}"),
            }
        } else if problem.is_empty() && lock(&self.prefs)["workspace"].is_string() {
            problem = "工作区不可用，请连接原盘后重新连接".into();
        }
        if value.is_null() {
            let out = Command::new(env::current_exe()?.with_file_name("tangd"))
                .arg("--environment")
                .stdin(Stdio::null())
                .output()?;
            ensure!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            value = serde_json::from_slice(&out.stdout)?;
            if self.client().is_err() {
                value["legacyFormat"] = json!(legacy_format(&lock(&self.prefs)));
            }
        }
        value["problem"] = json!(problem);
        {
            let _transition = lock(&self.initial);
            ensure!(scope == self.nonce(), "工作区已切换，请重新读取");
            value["prefs"] = lock(&self.prefs).clone();
        }
        value["suggested"] = json!(self.suggested);
        value["maximized"] = json!(w.is_maximized()?);
        value["mediaScope"] = json!(scope);
        value["nativePreview"] = json!(env::var("TANG_NATIVE_PREVIEW").as_deref() == Ok("1"));
        let note = std::mem::take(&mut *lock(&self.notice));
        if !note.is_empty() {
            notify(w, "warning", json!(note));
        }
        self.ready.store(true, Ordering::Release);
        Ok(value)
    }
    fn begin_exit(&self, w: Window, stop: bool) {
        if !self.ready.load(Ordering::Acquire) {
            let _ = w.destroy();
            return;
        }
        let mut closing = lock(&self.exit);
        if closing.is_some() {
            return;
        }
        let token = uid();
        *closing = Some((token.clone(), stop));
        drop(closing);
        notify(&w, "prepare-exit", json!(token));
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(20));
            let state = w.state::<Arc<Desk>>();
            let mut close = lock(&state.exit);
            if close.as_ref().is_some_and(|(k, _)| *k == token) {
                *close = None;
                notify(&w, "resume", V::Null);
                notify(&w, "warning", json!("尚未确认保存，请检查工程后再退出"));
            }
        });
    }
}
#[tauri::command]
async fn desktop(
    window: Window,
    desk: tauri::State<'_, Arc<Desk>>,
    method: String,
    args: V,
) -> Reply<V> {
    let state = desk.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        restricted(&window)
            .and_then(|_| state.route(&window, &method, args))
            .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|_| "桌面请求未能完成".to_owned())?
}
#[tauri::command]
fn monitor_audio(window: Window, desk: tauri::State<'_, Arc<Desk>>, args: V) -> Reply<V> {
    restricted(&window)
        .and_then(|_| desk.monitor(args))
        .map_err(|e| format!("{e:#}"))
}
#[tauri::command]
fn recording(
    window: Window,
    desk: tauri::State<'_, Arc<Desk>>,
    parts: usize,
    reference_parts: Option<usize>,
) -> Reply<String> {
    restricted(&window).map_err(|e| e.to_string())?;
    let token = uid();
    let mut sessions = lock(&desk.recordings);
    sessions.clear();
    let audio = Recording::new(&token, parts).map_err(|e| e.to_string())?;
    let reference = reference_parts
        .filter(|size| (25..=32 * 1024 * 1024).contains(size))
        .and_then(|size| Recording::new(&uid(), size).ok());
    sessions.insert(token.clone(), Take { audio, reference });
    Ok(token)
}
#[tauri::command]
fn record_chunk(
    window: Window,
    desk: tauri::State<'_, Arc<Desk>>,
    request: tauri::ipc::Request<'_>,
) -> Reply<()> {
    restricted(&window).map_err(|e| e.to_string())?;
    let key = request
        .headers()
        .get("x-recording")
        .and_then(|h| h.to_str().ok())
        .ok_or("录音授权无效")?;
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("录音格式无效".into());
    };
    let mut sessions = lock(&desk.recordings);
    let take = sessions.get_mut(key).ok_or("录音已结束")?;
    let file = if request.headers().contains_key("x-reference") {
        take.reference.as_mut().ok_or("无同步参考")?
    } else {
        &mut take.audio
    };
    file.append(bytes).map_err(|e| e.to_string())
}
// Tauri intercepts motion in the outer 5 px of undecorated GTK windows for
// resizing. Observe the generic event before that handler, without consuming it.
fn dock_edge(web: &webkit2gtk::WebView, win: Window, desk: Arc<Desk>) {
    use gtk::{gdk::EventType, glib::Propagation, prelude::WidgetExt};
    let inside = std::cell::Cell::new(false);
    web.connect_event(move |web, event| {
        let near = match event.event_type() {
            EventType::LeaveNotify => false,
            EventType::MotionNotify => event.coords().is_some_and(|(x, y)| {
                let bottom = y >= f64::from(web.allocated_height()) - 7.0;
                let left = x < 7.0;
                let right = x >= f64::from(web.allocated_width()) - 7.0;
                if !bottom && !left && !right {
                    return false;
                }
                let prefs = lock(&desk.prefs);
                prefs["dockAutoHide"] == true
                    && match get(&prefs, "dockPosition") {
                        "left" => left,
                        "right" => right,
                        _ => bottom,
                    }
            }),
            _ => return Propagation::Proceed,
        };
        if inside.replace(near) != near {
            notify(&win, "dock-edge", json!(near));
        }
        Propagation::Proceed
    });
}
fn run() -> Result<i32> {
    unsafe {
        libc::umask(0o077);
    }
    media::plugins()?;
    let desk = Arc::new(Desk::new()?);
    let _server = media::Broker::start(desk.clone())?;
    let init = desk.clone();
    // Builder::run exits the process without dropping the media socket guard.
    // Keep the exit status and let desktop-only resources unwind first.
    let app = tauri::Builder::default()
        .manage(desk.clone())
        .setup(move |app| {
            use gtk::prelude::Cast;
            use webkit2gtk::{
                PermissionRequestExt, SettingsExt, UserMediaPermissionRequest,
                UserMediaPermissionRequestExt, WebViewExt,
            };
            let win = app.get_webview_window("main").context("未创建主窗口")?;
            let dock_window = win.clone();
            win.with_webview(move |view| {
                let web = view.inner();
                dock_edge(&web, dock_window, init.clone());
                if let Some(ctx) = WebViewExt::context(&web) {
                    webkit2gtk::WebContextExt::set_cache_model(
                        &ctx,
                        webkit2gtk::CacheModel::DocumentViewer,
                    );
                }
                if let Some(settings) = WebViewExt::settings(&web) {
                    settings.set_enable_page_cache(false);
                    settings.set_enable_webgl(false);
                    // Avoid allocating a software GL context and framebuffers for a 2D UI.
                    if media::software_display() {
                        settings.set_hardware_acceleration_policy(
                            webkit2gtk::HardwareAccelerationPolicy::Never,
                        );
                    }
                    settings.set_enable_media_stream(true);
                    settings.set_media_playback_requires_user_gesture(false);
                }
                web.connect_permission_request(move |_, req| {
                    let grant = req
                        .downcast_ref::<UserMediaPermissionRequest>()
                        .is_some_and(|r| {
                            r.is_for_audio_device()
                                && !r.is_for_video_device()
                                && lock(&init.microphone)
                                    .take()
                                    .is_some_and(|t| t.elapsed().as_secs() < 12)
                        });
                    if grant {
                        req.allow()
                    } else {
                        req.deny()
                    }
                    true
                });
            })?;
            Ok(())
        })
        .register_asynchronous_uri_scheme_protocol("thumb", |ctx, req, respond| {
            let desk = ctx.app_handle().state::<Arc<Desk>>().inner().clone();
            tauri::async_runtime::spawn_blocking(move || {
                let value = media::image(&desk, req).unwrap_or_else(|_| {
                    tauri::http::Response::builder()
                        .status(404)
                        .body(Vec::new())
                        .unwrap()
                });
                respond.respond(value);
            });
        })
        .on_window_event(|w, event| {
            if let Some(win) = w.get_webview_window("main") {
                match event {
                    tauri::WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        w.state::<Arc<Desk>>().begin_exit(win, false);
                    }
                    tauri::WindowEvent::Resized(_) => notify(
                        &win,
                        "maximized",
                        json!(win.is_maximized().unwrap_or(false)),
                    ),
                    _ => {}
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            desktop,
            recording,
            record_chunk,
            monitor_audio
        ])
        .build(tauri::generate_context!())?;
    let status = app.run_return(|_, _| {});
    lock(&desk.recordings).clear();
    lock(&desk.monitor).take();
    Ok(status)
}
pub fn start() {
    let status = run().unwrap_or_else(|err| {
        eprintln!("棠剪启动失败 · {err:#}");
        1
    });
    std::process::exit(status)
}
