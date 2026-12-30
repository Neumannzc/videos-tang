//! Shared, bounded, local JSON-lines protocol. The engine authenticates the
//! local peer; callers never supply the identity used for agent authorization.
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, BufRead, BufReader, Write},
    os::unix::{
        fs::{DirBuilderExt, FileExt, MetadataExt, PermissionsExt},
        net::UnixStream,
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const WIRE: u32 = 2;
pub const MAX_REQUEST: usize = 2 * 1024 * 1024;
pub const MAX_INTERNAL: usize = 32 * 1024 * 1024;
pub const MAX_RESPONSE: usize = 64 * 1024 * 1024;

/// Only shipped presets can specify key management links or custom discovery paths.
pub fn provider_presets() -> &'static [Value] {
    static PRESETS: std::sync::OnceLock<Vec<Value>> = std::sync::OnceLock::new();
    PRESETS.get_or_init(|| {
        serde_json::from_str(include_str!("../../../packages/core/provider-presets.json"))
            .expect("bundled provider presets")
    })
}

/// Read SQLite's user_version without opening a connection. Even a read-only
/// connection may create WAL/SHM files. Validate the actual DB on the copy.
pub fn workspace_header(index: &fs::File) -> Result<u32> {
    let mut header = [0; 64];
    index
        .read_exact_at(&mut header, 0)
        .context("工作区索引不完整")?;
    ensure!(&header[..16] == b"SQLite format 3\0", "工作区索引无效");
    Ok(u32::from_be_bytes(header[60..64].try_into()?))
}

/// Renderer operations accepted on the main window. Engine and provider
/// methods are deliberately separate capabilities.
pub const DESKTOP: &[&str] = &[
    "window",
    "window.flushed",
    "openPending",
    "folder",
    "reveal",
    "external",
    "prefs",
    "studio.microphone",
    "studio.importSubs",
    "studio.saveSubs",
    "snapshot",
    "source.step",
    "review.compare",
    "studio.transcript",
    "studio.exchange",
    "clip.check",
    "studio.previews",
    "catalog.page",
    "catalog.detail",
    "workspace",
    "legacy",
    "migration",
    "backup",
    "import",
    "reconnect",
    "asset",
    "project",
    "scan",
    "storage.usage",
    "cache.clear",
    "trash.purge",
    "inspect",
    "download",
    "bili.login",
    "bili.logout",
    "bili.cancel",
    "bili.status",
    "models",
    "models.discover",
    "models.keys",
    "models.importKey",
    "pi.start",
    "pi.test",
    "pi.send",
    "pi.stop",
    "pi.select",
    "pi.approve",
    "pi.collect",
    "runtime.hardware",
    "runtime.models",
    "runtime.model.download",
    "runtime.model.control",
    "runtime.model.import",
    "runtime.model.activate",
    "runtime.model.benchmark",
    "runtime.model.remove",
    "runtime.model.storage",
    "runtime.source",
    "runtime.detect",
    "runtime.configure",
    "runtime.install",
    "runtime.cancel",
    "jobs.cancel",
    "jobs.retry",
    "jobs.clear",
    "video.info",
    "video.create_video",
    "video.production_status",
    "video.list_productions",
    "video.control_video",
    "video.edit_video",
    "video.semantic_search",
    "studio.list",
    "studio.open",
    "studio.save",
    "studio.create",
    "studio.copy",
    "studio.history",
    "studio.archive",
    "studio.pack",
    "studio.unpack",
    "wave",
    "edit",
    "discard",
    "proxy",
    "studio.record",
    "studio.sound",
    "studio.gpu",
    "studio.batch",
    "studio.render",
    "studio.cards",
    "studio.insight",
    "studio.search",
    "studio.clear",
    "studio.plan",
    "events",
    "studio.scrub",
    "studio.monitor",
];
pub const METHODS: &[&str] = &[
    "runtime.hardware",
    "runtime.models",
    "runtime.model.download",
    "runtime.model.control",
    "runtime.model.import",
    "runtime.model.activate",
    "runtime.model.benchmark",
    "runtime.model.remove",
    "runtime.model.storage",
    "info",
    "library_search",
    "import_assets",
    "bili_search",
    "submit_download",
    "analyze_assets",
    "semantic_search",
    "plan_video",
    "create_rough_cut",
    "list_films",
    "open_film",
    "export_film",
    "create_video",
    "production_status",
    "list_productions",
    "control_video",
    "edit_video",
    "task_status",
    "cancel_batch",
    "retry_task",
];
pub const TOOLS: &[&str] = &[
    "create_video",
    "analyze_assets",
    "production_status",
    "control_video",
    "edit_video",
    "bili_search",
    "library_search",
    "semantic_search",
    "create_rough_cut",
    "submit_download",
    "task_status",
    "cancel_batch",
];

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    #[serde(default)]
    pub id: Value,
    pub method: String,
    #[serde(default = "empty")]
    pub params: Value,
    #[serde(default)]
    pub wait: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
}
fn empty() -> Value {
    json!({})
}
impl Request {
    pub fn new(method: &str, params: Value) -> Self {
        Self {
            id: Value::Null,
            method: method.to_owned(),
            params,
            wait: false,
            operation: None,
            workspace: None,
        }
    }
    pub fn check(&self) -> Result<()> {
        ensure!(
            self.id.is_null()
                || self.id.is_i64()
                || self.id.as_str().is_some_and(|s| s.len() < 128),
            "请求编号无效"
        );
        ensure!(
            !self.method.is_empty() && self.method.len() <= 72 && self.params.is_object(),
            "请求格式无效"
        );
        if let Some(id) = &self.operation {
            ensure!(
                !id.is_empty()
                    && id.len() <= 128
                    && id
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c)),
                "操作编号无效"
            );
        }
        Ok(())
    }
}

pub fn reply(id: &Value, out: Result<Value>) -> Value {
    match out {
        Ok(r) => json!({"ok":true,"result":r,"id":id}),
        Err(e) => json!({"ok":false,"error":format!("{e:#}"),"id":id}),
    }
}
pub fn result(mut r: Value) -> Result<Value> {
    ensure!(
        r["ok"] == true,
        "{}",
        r["error"].as_str().unwrap_or("未得到有效响应")
    );
    Ok(r["result"].take())
}
pub fn uid() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut text = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        write!(text, "{b:02x}").unwrap();
    }
    text
}
pub fn sha(bytes: impl AsRef<[u8]>) -> String {
    hex(&Sha256::digest(bytes))
}
pub fn user_data() -> PathBuf {
    let base = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".local/share"));
    base.join("tang-video")
}
/// Run the one-shot importer outside any connected workspace. Only trusted
/// local callers and the native folder chooser have access to this entry.
pub fn upgrade_copy(source: &Path, folder: &Path, chat: bool) -> Result<Value> {
    let result = Command::new(env::current_exe()?.with_file_name("tangd"))
        .arg("--upgrade-copy")
        .arg(source)
        .arg(folder)
        .arg(if chat { "with-chat" } else { "skip-chat" })
        .stdin(Stdio::null())
        .output()
        .context("无法启动工作区导入")?;
    ensure!(
        result.status.success(),
        "导入失败 · {}",
        String::from_utf8_lossy(&result.stderr)
            .trim()
            .chars()
            .take(2048)
            .collect::<String>()
    );
    ensure!(result.stdout.len() <= MAX_REQUEST, "迁移回执异常");
    Ok(serde_json::from_slice(&result.stdout)?)
}
pub fn home() -> PathBuf {
    PathBuf::from(env::var_os("HOME").expect("需要设置 HOME"))
}
pub fn private_dir(path: &Path) -> Result<()> {
    ensure!(path.is_absolute(), "私有目录需要绝对路径");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)?;
    let m = fs::symlink_metadata(path)?;
    ensure!(
        m.is_dir() && m.uid() == unsafe { libc::geteuid() } && m.permissions().mode() & 0o077 == 0,
        "请使用当前用户私有的 0700 目录"
    );
    Ok(())
}
pub fn socket_for(root: &Path) -> Result<PathBuf> {
    let hash = sha(root.canonicalize()?.as_os_str().as_encoded_bytes());
    let runtime = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .into_iter()
        .chain([env::temp_dir()])
        .find(|p| p.is_absolute() && p.as_os_str().len() < 54 && p.is_dir())
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    let folder = runtime.join(format!("tang-{}", unsafe { libc::geteuid() }));
    private_dir(&folder)?;
    let path = folder.join(format!("{}.sock", &hash[..28]));
    ensure!(path.as_os_str().len() < 105, "私有套接字路径过长");
    Ok(path)
}
pub fn peer(stream: &UnixStream) -> Result<()> {
    let mut cred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut size = std::mem::size_of_val(&cred) as libc::socklen_t;
    use std::os::fd::AsRawFd;
    let ok = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut size,
        )
    };
    ensure!(
        ok == 0
            && size as usize == std::mem::size_of_val(&cred)
            && cred.uid == unsafe { libc::geteuid() },
        "本机服务身份不匹配"
    );
    Ok(())
}
pub fn line(input: &mut impl BufRead, limit: usize) -> Result<Option<Vec<u8>>> {
    use std::io::Read;
    let mut buf = Vec::new();
    if input.take(limit as u64 + 1).read_until(b'\n', &mut buf)? == 0 {
        return Ok(None);
    }
    ensure!(buf.len() <= limit, "请求或响应超过大小限制");
    Ok(Some(buf))
}
pub fn send(out: &mut impl Write, s: &impl Serialize) -> Result<()> {
    send_bytes(out, &serde_json::to_vec(s)?)
}
// A response which exceeds the wire budget has not written any bytes yet.
// Report it on the same request instead of closing a healthy connection.
pub fn send_reply(out: &mut impl Write, response: &Value) -> Result<()> {
    let bytes = serde_json::to_vec(response)?;
    if bytes.len() >= MAX_RESPONSE {
        return send(
            out,
            &reply(
                &response["id"],
                Err(anyhow::anyhow!("响应超过 64 MiB，请减少结果数量或分页获取")),
            ),
        );
    }
    send_bytes(out, &bytes)
}
fn send_bytes(out: &mut impl Write, bytes: &[u8]) -> Result<()> {
    ensure!(bytes.len() < MAX_RESPONSE, "响应过大，请分页获取");
    out.write_all(bytes)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}
#[derive(Clone, Debug)]
pub struct Client {
    pub socket: PathBuf,
    pub workspace: String,
    pub root: PathBuf,
}
impl Client {
    pub fn connect(socket: &Path) -> Result<Self> {
        let mut c = Self {
            socket: socket.into(),
            workspace: String::new(),
            root: PathBuf::new(),
        };
        let hello = c.call("info", empty())?;
        ensure!(
            hello["protocol"] == WIRE && hello["version"] == VERSION,
            "引擎版本不兼容，请结束旧任务后重启"
        );
        c.workspace = hello["workspace"]
            .as_str()
            .context("工作区编号缺失")?
            .into();
        c.root = PathBuf::from(hello["root"].as_str().context("工作区路径缺失")?);
        Ok(c)
    }
    pub fn launch(root: &Path, init: bool, expected: Option<&str>) -> Result<Self> {
        ensure!(root.is_absolute(), "工作区需要绝对路径");
        if init {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(root)?
        }
        let root = root.canonicalize().context("工作区不在线")?;
        let socket = socket_for(&root)?;
        let check = |c: Self| -> Result<Self> {
            ensure!(
                c.root == root && expected.is_none_or(|id| id == c.workspace),
                "工作区身份已变化，请重新选择"
            );
            Ok(c)
        };
        if let Ok(c) = Self::connect(&socket) {
            return check(c);
        }
        let engine = env::current_exe()?.with_file_name("tangd");
        let mut cmd = Command::new(&engine);
        cmd.arg("-w")
            .arg(&root)
            .arg("--socket")
            .arg(&socket)
            .arg("--managed");
        if init {
            cmd.arg("--init");
        }
        if let Some(id) = expected {
            cmd.arg("--expected").arg(id);
        }
        // Detach stdio and session. Closing the desktop must not cancel accepted work.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
        }
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context("无法启动工作区引擎 tangd")?;
        let err = child.stderr.take().unwrap();
        let origin = Instant::now();
        let mut failure = None;
        loop {
            if let Ok(c) = Self::connect(&socket) {
                thread::spawn(move || {
                    let mut stderr = err;
                    let _ = io::copy(&mut stderr, &mut io::sink());
                    let _ = child.wait();
                });
                return check(c);
            }
            if failure.is_none() && child.try_wait()?.is_some() {
                failure = Some(Instant::now());
            }
            if failure.is_some_and(|f| f.elapsed() > Duration::from_millis(250)) {
                use std::io::Read;
                let mut detail = String::new();
                let _ = err.take(2048).read_to_string(&mut detail);
                bail!("工作区引擎启动失败。{}", detail.trim());
            }
            if origin.elapsed() > Duration::from_secs(45) {
                bail!("工作区启动超时，请核对目录和正在运行的服务")
            }
            thread::sleep(Duration::from_millis(30));
        }
    }
    pub fn call(&self, method: &str, params: Value) -> Result<Value> {
        result(self.request(Request::new(method, params))?)
    }
    pub fn request(&self, mut r: Request) -> Result<Value> {
        r.check()?;
        if !self.workspace.is_empty() {
            r.workspace = Some(self.workspace.clone())
        }
        let mut s = UnixStream::connect(&self.socket).context("引擎未连接")?;
        peer(&s)?;
        s.set_write_timeout(Some(Duration::from_secs(15)))?;
        s.set_read_timeout(Some(Duration::from_secs(if r.method == "info" {
            8
        } else if r.wait {
            24 * 3600
        } else {
            240
        })))?;
        send(&mut s, &r)?;
        let bytes = line(&mut BufReader::new(s), MAX_RESPONSE)?.context("引擎连接中断")?;
        Ok(serde_json::from_slice(&bytes)?)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limits() {
        assert!(line(&mut &b"1234\n"[..], 4).is_err());
        assert!(Request::new("hello", json!(null)).check().is_err());
        assert!(
            serde_json::from_str::<Request>(r#"{"method":"info","session":"forged"}"#).is_err()
        );
        assert!(TOOLS.iter().all(|s| METHODS.contains(s)));
        assert_eq!(METHODS.len(), 29);
    }
}
