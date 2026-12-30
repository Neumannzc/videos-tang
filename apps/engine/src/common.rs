pub use crate::storage::Engine;
pub use anyhow::{anyhow, bail, ensure, Context, Result};
pub use rusqlite::{params, OptionalExtension};
pub use serde_json::{json, Value as V};
use sha2::{Digest, Sha256};
pub use std::fs::{self, File};
pub use std::path::{Path, PathBuf};
pub use std::sync::{
    atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering},
    Arc, Mutex, MutexGuard,
};
pub use std::time::{Duration, Instant};
use std::{
    io::{Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    },
    time::{SystemTime, UNIX_EPOCH},
};
pub use tang_protocol::{sha, uid, VERSION};

pub const DATA: &str = ".tang-workspace";
pub const RAW: &str = "videos-materials";
pub const CLIP: &str = "person-materials";
pub const MAX_JSON: u64 = 32 * 1024 * 1024;
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
pub fn valid_id(v: &str) -> bool {
    v.len() == 32
        && v.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
pub fn id(v: &str) -> Result<&str> {
    ensure!(valid_id(v), "记录编号无效");
    Ok(v)
}
pub fn text(v: &str, n: usize) -> Result<&str> {
    let v = v.trim();
    ensure!(
        !v.is_empty() && v.chars().count() <= n && v.chars().all(|c| !c.is_control()),
        "文本为空、过长或含控制字符"
    );
    Ok(v)
}
pub fn filename(v: &str) -> String {
    let name: String = v
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(50)
        .collect();
    let s = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if s.is_empty() {
        "未命名".into()
    } else {
        s.to_string()
    }
}
pub fn ext(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
pub fn picture(path: &Path) -> bool {
    matches!(
        ext(path).as_str(),
        "png" | "jpeg" | "jpg" | "webp" | "bmp" | "avif"
    )
}
pub fn media_file(path: &Path) -> bool {
    picture(path)
        || matches!(
            ext(path).as_str(),
            "mp4"
                | "m4v"
                | "webm"
                | "mov"
                | "mkv"
                | "avi"
                | "ts"
                | "mts"
                | "flv"
                | "wmv"
                | "mpg"
                | "mpeg"
                | "m2ts"
                | "ogv"
                | "mp3"
                | "m4a"
                | "ogg"
                | "opus"
                | "wav"
                | "flac"
                | "aac"
        )
}
pub fn bounded(v: i64, lo: i64, hi: i64) -> Result<i64> {
    ensure!((lo..=hi).contains(&v), "数值 {v} 超出范围 {lo} 到 {hi}");
    Ok(v)
}
pub trait Fields {
    fn s(&self, k: &str) -> &str;
    fn name<'a>(&'a self, k: &str, d: &'a str) -> &'a str;
    fn n(&self, k: &str, d: i64) -> i64;
    fn f(&self, k: &str, d: f64) -> f64;
    fn b(&self, k: &str) -> bool;
    fn arr(&self, k: &str) -> &[V];
    fn field(&self, k: &str) -> Result<&str>;
    fn range(&self, k: &str, d: i64, min: i64, max: i64) -> Result<i64>;
}
impl Fields for V {
    fn s(&self, k: &str) -> &str {
        self[k].as_str().unwrap_or("")
    }
    fn name<'a>(&'a self, k: &str, d: &'a str) -> &'a str {
        self[k].as_str().filter(|s| !s.is_empty()).unwrap_or(d)
    }
    fn n(&self, k: &str, d: i64) -> i64 {
        self[k].as_i64().unwrap_or(d)
    }
    fn f(&self, k: &str, d: f64) -> f64 {
        self[k].as_f64().unwrap_or(d)
    }
    fn b(&self, k: &str) -> bool {
        self[k].as_bool().unwrap_or(false)
    }
    fn arr(&self, k: &str) -> &[V] {
        self[k].as_array().map(Vec::as_slice).unwrap_or_default()
    }
    fn field(&self, k: &str) -> Result<&str> {
        self[k]
            .as_str()
            .filter(|s| !s.is_empty())
            .with_context(|| format!("缺少 {k}"))
    }
    fn range(&self, k: &str, d: i64, min: i64, max: i64) -> Result<i64> {
        match self.get(k) {
            Some(v) => bounded(
                v.as_i64().with_context(|| format!("{k} 应为整数"))?,
                min,
                max,
            ),
            None => bounded(d, min, max),
        }
    }
}
pub fn merge(v: &mut V, p: V) {
    if let (Some(target), V::Object(values)) = (v.as_object_mut(), p) {
        target.extend(values)
    }
}
pub fn fields(v: &V, keys: &[&str]) -> V {
    let mut r = json!({});
    for k in keys {
        if let Some(data) = v.get(*k) {
            r[*k] = data.clone()
        }
    }
    r
}
pub fn parse(s: String) -> Result<V> {
    Ok(serde_json::from_str(&s)?)
}
pub fn read_json(path: &Path) -> Result<V> {
    let mut f = open_regular(path)?;
    ensure!(f.metadata()?.len() <= MAX_JSON, "文件过大");
    let mut b = Vec::new();
    Read::by_ref(&mut f)
        .take(MAX_JSON + 1)
        .read_to_end(&mut b)?;
    ensure!(b.len() as u64 <= MAX_JSON, "文件过大");
    Ok(serde_json::from_slice(&b)?)
}
pub fn open_regular(path: &Path) -> Result<File> {
    let f = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    ensure!(f.metadata()?.is_file(), "需要普通文件");
    Ok(f)
}
pub fn mkdir(path: &Path) -> Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)?;
    ensure!(fs::symlink_metadata(path)?.is_dir(), "目录无效或为符号链接");
    Ok(())
}
/// Only accept normal relative components, even if the file is not created yet.
pub fn inside(base: &Path, relative: impl AsRef<Path>) -> Result<PathBuf> {
    let mut p = base.to_owned();
    ensure!(fs::symlink_metadata(base)?.is_dir(), "根目录已变化");
    for c in relative.as_ref().components() {
        let std::path::Component::Normal(name) = c else {
            bail!("相对路径无效")
        };
        p.push(name);
        match fs::symlink_metadata(&p) {
            Ok(m) => ensure!(!m.is_symlink(), "拒绝符号链接"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    ensure!(p != base, "路径不能为空");
    Ok(p)
}
pub fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().context("没有父目录")?;
    mkdir(parent)?;
    let tmp = parent.join(format!(".{}.part", uid()));
    let mut f = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    let res = (|| {
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        sync_dir(parent)
    })();
    if res.is_err() {
        let _ = fs::remove_file(tmp);
    }
    res
}
pub fn save(path: &Path, data: &V) -> Result<()> {
    atomic(path, &serde_json::to_vec(data)?)
}
pub fn sync_dir(parent: &Path) -> Result<()> {
    File::open(parent)?.sync_all()?;
    Ok(())
}
pub fn publish(src: &Path, dst: &Path) -> Result<()> {
    let file = open_regular(src)?;
    file.sync_all()?;
    let p = dst.parent().context("没有目标目录")?;
    mkdir(p)?;
    let a = std::ffi::CString::new(src.as_os_str().as_bytes())?;
    let b = std::ffi::CString::new(dst.as_os_str().as_bytes())?;
    let rc = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            a.as_ptr(),
            libc::AT_FDCWD,
            b.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if rc != 0 {
        let e = std::io::Error::last_os_error();
        if matches!(
            e.raw_os_error(),
            Some(libc::ENOSYS | libc::EOPNOTSUPP | libc::EINVAL)
        ) {
            fs::hard_link(src, dst)?;
            let _ = fs::remove_file(src);
        } else {
            return Err(e.into());
        }
    }
    sync_dir(p)
}
pub fn publish_folder(src: &Path, dst: &Path) -> Result<()> {
    let parent = dst.parent().context("没有目标目录")?;
    sync_dir(src)?;
    let from = std::ffi::CString::new(src.as_os_str().as_bytes())?;
    let to = std::ffi::CString::new(dst.as_os_str().as_bytes())?;
    if unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    sync_dir(parent)
}
pub fn allocate(folder: &Path, name: &str, extension: &str) -> Result<PathBuf> {
    ensure!(
        extension.len() <= 12 && extension.bytes().all(|c| c.is_ascii_alphanumeric()),
        "不支持的扩展名"
    );
    let base = filename(name);
    for k in 0..10000 {
        let suffix = if k == 0 {
            String::new()
        } else {
            format!(" ({k})")
        };
        let p = folder.join(format!("{base}{suffix}.{extension}"));
        if !p.try_exists()? {
            return Ok(p);
        }
    }
    bail!("同名文件过多，请改名")
}
pub fn hash_file(file: &Path) -> Result<String> {
    copy_hash(file, None, &Cancel::new())
}
pub fn copy_hash(file: &Path, to: Option<&Path>, stop: &Cancel) -> Result<String> {
    let mut f = open_regular(file)?;
    let mut out = to
        .map(|p| {
            File::options()
                .write(true)
                .mode(0o600)
                .create_new(true)
                .open(p)
        })
        .transpose()?;
    let mut hash = Sha256::new();
    let mut b = vec![0u8; 256 * 1024];
    loop {
        stop.check()?;
        let n = f.read(&mut b)?;
        if n == 0 {
            break;
        }
        hash.update(&b[..n]);
        if let Some(g) = out.as_mut() {
            g.write_all(&b[..n])?;
        }
    }
    if let Some(f) = out {
        f.sync_all()?
    }
    Ok(tang_protocol::hex(&hash.finalize()))
}
pub fn free(path: &Path) -> u64 {
    let Ok(p) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return 0;
    };
    let mut s = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    unsafe {
        if libc::statvfs(p.as_ptr(), s.as_mut_ptr()) != 0 {
            return 0;
        }
        let s = s.assume_init();
        s.f_bavail.saturating_mul(s.f_frsize)
    }
}
pub fn dir_size(path: &Path) -> u64 {
    walkdir::WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok().map(|m| m.len()))
        .sum()
}
pub struct Stage(pub PathBuf, u64, u64);
impl Stage {
    pub fn new(path: &Path) -> Result<Self> {
        mkdir(path)?;
        let p = path.join(format!(".tang-stage-{}", uid()));
        fs::DirBuilder::new().mode(0o700).create(&p)?;
        let m = fs::symlink_metadata(&p)?;
        Ok(Self(p, m.dev(), m.ino()))
    }
    pub fn tracked(path: &Path, workspace: &str) -> Result<Self> {
        let staging = Self::new(path)?;
        save(
            &staging.0.join(".tang-attempt"),
            &json!({"workspace":workspace,"entry":staging.0.file_name().unwrap_or_default().to_string_lossy(),"inode":staging.2}),
        )?;
        Ok(staging)
    }
    pub fn recover(dir: &Path, workspace: &str) -> Result<()> {
        if !dir.is_dir() {
            return Ok(());
        }
        for entry in fs::read_dir(dir)?.flatten() {
            let name = entry.file_name();
            let Some(s) = name.to_str() else { continue };
            if !s.strip_prefix(".tang-stage-").is_some_and(valid_id) || !entry.file_type()?.is_dir()
            {
                continue;
            }
            let path = entry.path();
            let Ok(v) = read_json(&path.join(".tang-attempt")) else {
                continue;
            };
            if v["workspace"] == workspace
                && v["entry"] == s
                && v["inode"] == entry.metadata()?.ino()
            {
                fs::remove_dir_all(path)?;
            }
        }
        Ok(())
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        if fs::symlink_metadata(&self.0)
            .is_ok_and(|m| m.is_dir() && m.dev() == self.1 && m.ino() == self.2)
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
#[cfg(feature = "fault-injection")]
pub fn interrupt_at(label: &str) {
    if std::env::var("TANG_TEST_FAILURE").as_deref() == Ok(label) {
        unsafe {
            libc::kill(libc::getpid(), libc::SIGKILL);
        }
    }
}
#[cfg(not(feature = "fault-injection"))]
#[inline(always)]
pub fn interrupt_at(_label: &str) {}
#[cfg(feature = "fault-injection")]
pub fn hold_at(label: &str, c: &Cancel) -> Result<()> {
    if std::env::var("TANG_TEST_HOLD").as_deref() == Ok(label) {
        let mark = std::env::temp_dir().join(format!("tang-gate-{label}"));
        File::options().write(true).create_new(true).open(&mark)?;
        let begin = Instant::now();
        while mark.try_exists()? {
            c.check()?;
            ensure!(begin.elapsed().as_secs() < 20, "故障演练等待超时");
            std::thread::sleep(Duration::from_millis(12));
        }
    }
    Ok(())
}
#[cfg(not(feature = "fault-injection"))]
#[inline(always)]
pub fn hold_at(_label: &str, _c: &Cancel) -> Result<()> {
    Ok(())
}
#[derive(Clone, Default)]
pub struct Cancel(pub Arc<AtomicU8>);
impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn reason(&self) -> u8 {
        self.0.load(Ordering::Acquire)
    }
    pub fn stop(&self, why: u8) {
        let _ = self
            .0
            .compare_exchange(0, why, Ordering::AcqRel, Ordering::Acquire);
    }
    pub fn check(&self) -> Result<()> {
        match self.reason() {
            0 => Ok(()),
            1 => bail!("任务已暂停"),
            2 => bail!("任务已取消"),
            _ => bail!("任务中断"),
        }
    }
}
