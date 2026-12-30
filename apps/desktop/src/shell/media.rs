//! WebKit's GStreamer process gets a descriptor for a validated current
//! workspace asset. The WebView never provides a file path.
use super::*;
use std::{
    io::{BufReader, Read},
    os::{
        fd::AsRawFd,
        unix::{
            fs::{FileTypeExt, MetadataExt},
            net::{UnixListener, UnixStream},
        },
    },
    sync::mpsc,
    thread,
};
use tauri::http::{Request, Response};

pub struct Broker {
    path: PathBuf,
    identity: (u64, u64),
}
impl Drop for Broker {
    fn drop(&mut self) {
        if fs::symlink_metadata(&self.path)
            .is_ok_and(|m| m.file_type().is_socket() && (m.dev(), m.ino()) == self.identity)
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

// After a crash there is no Drop. Only consider sockets from our own
// per-desktop namespace, and only if their original process is gone.
// A workspace engine can outlive the window and has a different name.
fn reap_media_sockets(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some((pid, id)) = name
            .to_str()
            .and_then(|s| s.strip_prefix("m-"))
            .and_then(|s| s.strip_suffix(".sock"))
            .and_then(|s| s.split_once('-'))
        else {
            continue;
        };
        let Ok(pid) = pid.parse::<libc::pid_t>() else {
            continue;
        };
        if pid <= 0
            || !valid_id(id)
            || unsafe { libc::kill(pid, 0) } == 0
            || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
        {
            continue;
        }
        let path = entry.path();
        let Ok(m) = fs::symlink_metadata(&path) else {
            continue;
        };
        if m.file_type().is_socket() && m.uid() == unsafe { libc::geteuid() } {
            drop(Broker {
                path,
                identity: (m.dev(), m.ino()),
            });
        }
    }
}
impl Broker {
    pub fn start(desk: Arc<Desk>) -> Result<Self> {
        let name = format!("m-{}-{}.sock", std::process::id(), uid());
        let sub = format!("tang-{}", unsafe { libc::geteuid() });
        let dir = env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && p.join(&sub).join(&name).as_os_str().len() < 108)
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join(sub);
        tang_protocol::private_dir(&dir)?;
        reap_media_sockets(&dir);
        let path = dir.join(name);
        let server = UnixListener::bind(&path)?;
        let meta = fs::symlink_metadata(&path)?;
        let broker = Self {
            path,
            identity: (meta.dev(), meta.ino()),
        };
        env::set_var("TANG_MEDIA_SOCKET", &broker.path);
        let (send, recv) = mpsc::sync_channel::<UnixStream>(32);
        let recv = Arc::new(Mutex::new(recv));
        for _ in 0..3 {
            let desk = desk.clone();
            let recv = recv.clone();
            thread::Builder::new()
                .name("tang-playback".into())
                .spawn(move || loop {
                    let request = lock(&recv).recv();
                    let Ok(s) = request else { break };
                    let _ = grant(&desk, s);
                })?;
        }
        thread::Builder::new()
            .name("tang-media".into())
            .spawn(move || {
                for connection in server.incoming() {
                    let Ok(s) = connection else { break };
                    let _ = send.try_send(s);
                }
            })?;
        Ok(broker)
    }
}
fn resolve(desk: &Desk, path: &str, time: Option<i64>, stream: bool) -> Result<(File, String)> {
    let parts = path.split('/').collect::<Vec<_>>();
    let [nonce, kind, id] = parts.as_slice() else {
        bail!("媒体请求无效")
    };
    ensure!(
        valid_id(id)
            && valid_id(nonce)
            && if stream {
                matches!(*kind, "proxy" | "file")
            } else {
                matches!(*kind, "thumb" | "poster" | "image" | "scrub" | "frame")
            },
        "媒体编号无效"
    );
    let client = desk.bound(nonce)?;
    let loc = client.call(
        "file",
        json!({"kind":if *kind=="image"{"file"}else{kind},"id":id,"at":time}),
    )?;
    let path = PathBuf::from(loc.as_str().context("文件已移走")?);
    ensure!(
        path.starts_with(&client.root) && path.canonicalize()? == path,
        "拒绝越界访问"
    );
    let file = regular(&path)?;
    desk.bound(nonce)?;
    Ok((
        file,
        path.extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase(),
    ))
}
fn grant(desk: &Desk, s: UnixStream) -> Result<()> {
    tang_protocol::peer(&s)?;
    s.set_read_timeout(Some(Duration::from_secs(1)))?;
    s.set_write_timeout(Some(Duration::from_secs(2)))?;
    let bytes = tang_protocol::line(&mut BufReader::new(&s), 120)?.context("请求为空")?;
    let (f, _) = resolve(desk, std::str::from_utf8(&bytes)?.trim_end(), None, true)?;
    let mut byte = b'+';
    let mut io = libc::iovec {
        iov_base: std::ptr::addr_of_mut!(byte).cast(),
        iov_len: 1,
    };
    // The ancillary buffer must be aligned for cmsghdr on both sides.
    let mut aux = [0usize; 8];
    unsafe {
        let mut msg: libc::msghdr = std::mem::zeroed();
        let size = std::mem::size_of::<libc::c_int>() as u32;
        msg.msg_iov = &mut io;
        msg.msg_iovlen = 1;
        msg.msg_control = aux.as_mut_ptr().cast();
        msg.msg_controllen = libc::CMSG_SPACE(size) as usize;
        ensure!(
            msg.msg_controllen <= std::mem::size_of_val(&aux),
            "系统不支持文件授权"
        );
        let h = libc::CMSG_FIRSTHDR(&msg);
        ensure!(!h.is_null(), "系统不支持文件授权");
        (*h).cmsg_level = libc::SOL_SOCKET;
        (*h).cmsg_type = libc::SCM_RIGHTS;
        (*h).cmsg_len = libc::CMSG_LEN(size) as usize;
        std::ptr::write_unaligned(libc::CMSG_DATA(h).cast::<libc::c_int>(), f.as_raw_fd());
        ensure!(
            libc::sendmsg(s.as_raw_fd(), &msg, libc::MSG_NOSIGNAL) == 1,
            "文件授权失败"
        );
    }
    Ok(())
}
pub fn image(desk: &Desk, req: Request<Vec<u8>>) -> Result<Response<Vec<u8>>> {
    let uri = req.uri();
    ensure!(
        req.method() == "GET" && uri.host() == Some("localhost"),
        "缩略图请求无效"
    );
    let at = uri
        .query()
        .and_then(|query| query.strip_prefix("at="))
        .and_then(|v| v.parse().ok());
    if let [scope, "motion", id] = uri
        .path()
        .trim_start_matches('/')
        .split('/')
        .collect::<Vec<_>>()
        .as_slice()
    {
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        ensure!(
            valid_id(scope) && valid_id(id) && at.is_some(),
            "无效的预览请求"
        );
        let data = desk
            .bound(scope)?
            .call("file", json!({"kind":"motion","id":id,"at":at}))?;
        desk.bound(scope)?;
        let jpeg = STANDARD.decode(data.as_str().context("预览画面不可用")?)?;
        return Ok(Response::builder()
            .header("Content-Type", "image/jpeg")
            .header("Access-Control-Allow-Origin", "tauri://localhost")
            .header("Cache-Control", "no-store")
            .body(jpeg)?);
    }
    let (f, ext) = resolve(desk, uri.path().trim_start_matches('/'), at, false)?;
    let mime = match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        "avif" => "image/avif",
        _ => bail!("不支持此格式"),
    };
    let size = f.metadata()?.len();
    ensure!(size <= 64 * 1024 * 1024, "图片过大");
    let mut body = Vec::with_capacity(size as usize);
    f.take(size).read_to_end(&mut body)?;
    Ok(Response::builder()
        .header("Content-Type", mime)
        .header("Access-Control-Allow-Origin", "tauri://localhost")
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "no-store")
        .body(body)?)
}
pub fn software_display() -> bool {
    env::var("LIBGL_ALWAYS_SOFTWARE").is_ok_and(|v| matches!(v.as_str(), "1" | "true" | "yes"))
}
pub fn plugins() -> Result<()> {
    // In explicitly software-only sessions GLVND still enumerates hardware
    // drivers. Avoid loading a second EGL implementation into GTK and WebKit.
    // An explicit user choice, and every hardware session, stays untouched.
    let mesa = Path::new("/usr/share/glvnd/egl_vendor.d/50_mesa.json");
    if software_display()
        && mesa.is_file()
        && env::var_os("__EGL_VENDOR_LIBRARY_FILENAMES").is_none()
        && env::var_os("__EGL_VENDOR_LIBRARY_DIRS").is_none()
    {
        env::set_var("__EGL_VENDOR_LIBRARY_FILENAMES", mesa);
    }
    let mut resources = env::current_exe()?.with_file_name("resources");
    if !resources.is_dir() {
        resources = env::var_os("TANG_RESOURCES")
            .map(PathBuf::from)
            .context("缺少资源目录，请重新安装")?;
        ensure!(resources.is_absolute(), "资源路径无效");
    }
    let path = resources.join("gstreamer").canonicalize()?;
    ensure!(
        path.join("libgsttangmedia.so").is_file(),
        "缺少工作区播放器插件"
    );
    env::set_var("GST_PLUGIN_PATH", &path);
    env::set_var("GST_PLUGIN_PATH_1_0", path);
    env::set_var("WEBKIT_GST_ALLOWED_URI_PROTOCOLS", "tangmedia");
    // Avoid GPU pipeline startup stalls in WebKit during a seek / rate
    // change. Prefer bounded gst-libav for interactive previews. FFmpeg's
    // independent hardware composition and export paths are unaffected.
    if env::var_os("GST_PLUGIN_FEATURE_RANK").is_none() {
        env::set_var("GST_PLUGIN_FEATURE_RANK","avdec_h264:512,avdec_h265:512,avdec_vp9:512,avdec_av1:512,openh264dec:64,nvh264dec:64,nvh265dec:64,nvvp9dec:64");
    }
    // Keep decode buffers outside WebKit's general object cache and allow
    // the allocator to return large frame pools when the player detaches.
    for (key, value) in [
        // The GL sink can return black frames to drawImage even as the
        // video clock advances. Use WebKit's software video sink by default.
        ("WEBKIT_GST_DISABLE_GL_SINK", "1"),
        ("WEBKIT_GST_DISABLE_FAST_MALLOC", "1"),
        ("MALLOC_ARENA_MAX", "2"),
        ("MALLOC_TRIM_THRESHOLD_", "262144"),
        ("WEBKIT_SKIA_CPU_PAINTING_THREADS", "3"),
    ] {
        if env::var_os(key).is_none() {
            env::set_var(key, value);
        }
    }
    Ok(())
}
