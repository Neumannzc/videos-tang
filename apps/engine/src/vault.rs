//! Never serialize authentication material to the configuration or catalog.
use crate::common::*;
use std::{
    collections::HashMap,
    ffi::{c_char, CStr, CString},
    sync::OnceLock,
};
unsafe extern "C" {
    fn tang_secret_ready() -> i32;
    fn tang_secret_get(key: *const c_char) -> *mut c_char;
    fn tang_secret_free(ptr: *mut c_char);
    fn tang_secret_save(key: *const c_char, value: *const c_char) -> i32;
}
#[derive(Default)]
struct Session {
    entries: HashMap<String, (String, String)>,
}
fn session() -> MutexGuard<'static, Session> {
    static MEM: OnceLock<Mutex<Session>> = OnceLock::new();
    lock(MEM.get_or_init(Default::default))
}
pub fn secure() -> bool {
    static READY: OnceLock<Mutex<Option<(Instant, bool)>>> = OnceLock::new();
    if !std::env::var("DBUS_SESSION_BUS_ADDRESS").is_ok_and(|v| !v.is_empty() && v != "disabled:") {
        return false;
    }
    let mut state = lock(READY.get_or_init(Default::default));
    if let Some((t, value)) = *state {
        if t.elapsed() < Duration::from_secs(5) {
            return value;
        }
    }
    let value = unsafe { tang_secret_ready() != 0 };
    *state = Some((Instant::now(), value));
    value
}
// Engines serving different workspaces share the desktop user. Only a
// generation and revocation flag cross that boundary, never a temporary key.
fn marker(k: &str) -> Result<PathBuf> {
    inside(&data_dir()?, format!("credential-scopes/{}.json", sha(k)))
}
fn status(p: &std::path::Path) -> Result<(String, bool)> {
    if !p.try_exists()? {
        return Ok((String::new(), false));
    }
    let v = read_json(p)?;
    Ok((
        id(v.field("generation")?)?.into(),
        v["revoked"].as_bool().context("凭据状态异常")?,
    ))
}
fn transient_value(k: &str, rev: &str) -> Option<String> {
    let mut mem = session();
    if let Some((generation, s)) = mem.entries.get(k) {
        if generation == rev {
            return Some(s.to_string());
        }
        mem.entries.remove(k);
    }
    None
}
pub fn transient(k: &str) -> bool {
    marker(k)
        .and_then(|p| status(&p))
        .is_ok_and(|(rev, _)| transient_value(k, &rev).is_some())
}
pub fn get(k: &str) -> Option<String> {
    let path = marker(k).ok()?;
    let (generation, revoked) = status(&path).ok()?;
    if let Some(value) = transient_value(k, &generation) {
        return Some(value);
    }
    if revoked || !secure() {
        return None;
    }
    let key = CString::new(k).ok()?;
    let value = unsafe {
        let p = tang_secret_get(key.as_ptr());
        if p.is_null() {
            return None;
        }
        let s = CStr::from_ptr(p).to_string_lossy().into_owned();
        tang_secret_free(p);
        s
    };
    let (current, revoked) = status(&path).ok()?;
    (!revoked && current == generation).then_some(value)
}
pub fn set(k: &str, data: Option<&str>) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let key = CString::new(k)?;
    let value = data.map(CString::new).transpose()?;
    let path = marker(k)?;
    mkdir(path.parent().context("凭据状态目录无效")?)?;
    let guard = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path.with_extension("lock"))?;
    guard.try_lock().context("其他工作区正在更新凭据")?;
    let (_, revoked) = status(&path)?;
    let generation = uid();
    if data.is_none() {
        // Even if the desktop keyring is locked, a restart cannot restore a
        // credential which the user explicitly revoked.
        save(&path, &json!({"generation":generation,"revoked":true}))?;
        session().entries.remove(k);
        if secure() && unsafe { tang_secret_save(key.as_ptr(), std::ptr::null()) == 0 } {
            bail!("已停用凭据，密钥环清除失败，请解锁后再次清除")
        }
        return Ok(());
    }
    let stored =
        secure() && unsafe { tang_secret_save(key.as_ptr(), value.unwrap().as_ptr()) != 0 };
    // A failed write only overrides the secret for this process. The previous
    // encrypted entry and any explicit revocation survive the next launch.
    save(
        &path,
        &json!({"generation":generation,"revoked":!stored&&revoked}),
    )?;
    let mut mem = session();
    if stored {
        mem.entries.remove(k);
    } else {
        mem.entries
            .insert(k.into(), (generation, data.unwrap().to_owned()));
    }
    Ok(())
}
pub fn data_dir() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|v| PathBuf::from(v).join(".local/share")))
        .context("找不到当前用户目录")?;
    let dir = base.join("tang-video/native");
    mkdir(&dir)?;
    Ok(dir)
}
