//! Source monitor. Keep a single bounded, isolated demuxer warm for adjacent
//! seeks. Paused frames are resolved using presentation timestamps. The browser
//! receives an image via its scoped media protocol, never raw frames in JSON.
use crate::{
    clocked::Reader,
    common::*,
    graphics::Layer,
    process::{self, ChildGroup},
    task::Lane,
};
use std::{
    io::{self, Read, Seek, Write},
    os::fd::{AsRawFd, FromRawFd},
    process::Stdio,
};

struct OpenSource {
    key: String,
    reader: Reader,
    frame: Layer,
}
// Playback frames go back through the pipe and never enter the still cache.
// The first field is a timestamp for a still/step, a byte count for playback.
type Reply = (i64, Vec<u8>);
const MAX_FRAME: usize = 4 * 1024 * 1024;
fn decode(last: &mut Option<OpenSource>, req: V) -> Result<Reply> {
    let key = req.field("key")?;
    if last.as_ref().is_none_or(|s| s.key != key) {
        last.take();
        let reader = Reader::open(
            Path::new(req.field("lib")?),
            Path::new(req.field("source")?),
            req.n("rotate", 0),
        )?;
        let w = req.range("w", 0, 2, 1920)?;
        let h = req.range("h", 0, 2, 1920)?;
        *last = Some(OpenSource {
            key: key.into(),
            reader,
            frame: Layer::empty(w as usize, h as usize),
        });
    }
    let OpenSource { reader, frame, .. } = last.as_mut().unwrap();
    let at = req.range("at", 0, 0, 604800000)?;
    if let Some(step) = req["direction"].as_i64() {
        return Ok((reader.step(at, step)?, vec![]));
    }
    reader.sample(at as f64, frame)?;
    if req.b("motion") {
        let fd = unsafe { libc::memfd_create(c"tang-preview".as_ptr(), libc::MFD_CLOEXEC) };
        ensure!(fd >= 0, "无法创建预览缓冲区");
        let mut buf = unsafe { File::from_raw_fd(fd) };
        reader.write_jpeg(&buf, frame)?;
        buf.rewind()?;
        let mut jpeg = Vec::new();
        buf.take(MAX_FRAME as u64 + 1).read_to_end(&mut jpeg)?;
        ensure!((1..=MAX_FRAME).contains(&jpeg.len()), "预览帧过大");
        return Ok((jpeg.len() as i64, jpeg));
    }
    let f = File::options()
        .create_new(true)
        .write(true)
        .open(req.field("dest")?)?;
    reader.write_jpeg(&f, frame)?;
    Ok((at, vec![]))
}

pub fn worker() -> Result<()> {
    let mut input = io::stdin().lock();
    let mut last = None;
    while let Some(line) = tang_protocol::line(&mut input, 32768)? {
        let (at, jpeg) = decode(&mut last, serde_json::from_slice(&line)?).unwrap_or((-1, vec![]));
        if at < 0 {
            last.take();
        }
        let mut out = io::stdout().lock();
        out.write_all(&at.to_le_bytes())?;
        out.write_all(&jpeg)?;
        out.flush()?;
    }
    Ok(())
}

// PR_SET_PDEATHSIG is tied to the spawning thread. Reader lifetime must
// be independent of ephemeral IPC threads.
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
type Request = (V, SyncSender<Result<Reply>>);
pub struct Viewer {
    requests: SyncSender<Request>,
    metadata: Mutex<Option<(String, V)>>,
}
impl Viewer {
    pub fn new() -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<Request>(1);
        std::thread::Builder::new()
            .name("source-monitor".into())
            .spawn(move || {
                let mut player: Option<Player> = None;
                loop {
                    let (data, reply) = match rx.recv_timeout(Duration::from_millis(1400)) {
                        Ok(v) => v,
                        Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => {
                            player.take();
                            continue;
                        }
                    };
                    let result = (|| {
                        if player.is_none() {
                            player = Some(Player::start()?);
                        }
                        player.as_mut().unwrap().request(&data)
                    })();
                    if result.is_err() {
                        player.take();
                    }
                    let _ = reply.send(result);
                }
            })?;
        Ok(Self {
            requests: tx,
            metadata: Mutex::new(None),
        })
    }
    pub fn frame(&self, data: V) -> Result<i64> {
        Ok(self.request(data)?.0)
    }
    fn request(&self, data: V) -> Result<Reply> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.requests
            .send((data, tx))
            .map_err(|_| anyhow!("取帧服务已停止"))?;
        rx.recv_timeout(Duration::from_secs(14))
            .context("等待视频画面超时")?
    }
}
struct Player {
    child: ChildGroup,
}
impl Player {
    fn start() -> Result<Self> {
        let mut cmd = process::isolated("/proc/self/exe");
        cmd.arg("--frames")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        Ok(Self {
            child: process::spawn(&mut cmd, 1800)?,
        })
    }
    fn request(&mut self, data: &V) -> Result<Reply> {
        let proc = &mut self.child.0;
        tang_protocol::send(proc.stdin.as_mut().context("取帧器未连接")?, data)?;
        let stream = proc.stdout.as_mut().context("取帧器未连接")?;
        let mut wait = libc::pollfd {
            fd: stream.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        ensure!(
            unsafe { libc::poll(&mut wait, 1, 12000) } > 0,
            "媒体取帧超时"
        );
        let mut stamp = [0; 8];
        stream.read_exact(&mut stamp)?;
        let ms = i64::from_le_bytes(stamp);
        ensure!(ms >= 0, "无法取出目标帧");
        let mut jpeg = vec![];
        if data.b("motion") {
            ensure!((1..=MAX_FRAME as i64).contains(&ms), "预览帧长度无效");
            jpeg.resize(ms as usize, 0);
            stream.read_exact(&mut jpeg)?;
        }
        Ok((ms, jpeg))
    }
}
fn view_key(a: &V) -> Result<String> {
    Ok(sha(serde_json::to_vec(&(
        VERSION,
        a.s("sha"),
        a["stamp"].as_f64(),
        a.s("id"),
    ))?))
}
impl Engine {
    pub fn adjacent(&self, request: &V) -> Result<V> {
        let a = self.asset(request.s("id"))?;
        let source = self.live(&a)?;
        let ms = request.range("at", 0, 0, 604800000)?;
        let direction = request.range("direction", 0, -1, 1)?;
        ensure!(
            direction != 0 && a.n("width", 0) > 0 && !picture(&source),
            "请选择视频并指定前后方向"
        );
        let c = Cancel::new();
        let _permit = self.jobs.enter(Lane::Scrub, &c)?;
        let mut req = self.view_request(&a, &source, ms, &c)?;
        req["direction"] = json!(direction);
        let at = self.player.frame(req)?.min((a.n("duration", 1) - 1).max(0));
        ensure!(self.live(&a)? == source, "定位期间素材已变化");
        Ok(json!(at))
    }
    fn view_request(&self, a: &V, source: &Path, at: i64, c: &Cancel) -> Result<V> {
        let key = view_key(a)?;
        // Older workspace rows omit rotation. Avoid starting ffprobe for
        // every frame while a single source is playing.
        let m = if a["rotation"].is_null() {
            let cached = lock(&self.player.metadata).clone();
            if let Some((_, meta)) = cached.filter(|(k, _)| *k == key) {
                meta
            } else {
                let meta = self.probe(source, c)?;
                *lock(&self.player.metadata) = Some((key.clone(), meta.clone()));
                meta
            }
        } else {
            a.clone()
        };
        let scale = (1120. / m.f("width", 1.).max(m.f("height", 1.))).min(1.);
        let even = |k: &str| ((m.f(k, 1.) * scale / 2.).round() as i64 * 2).max(2);
        Ok(
            json!({"lib":self.runtime.resources.join("libtangdecode.so"),"source":source,
             "key":key,"rotate":m.n("rotation",0),"w":even("width"),"h":even("height"),"at":at}),
        )
    }
    pub fn motion_frame(&self, request: &V) -> Result<V> {
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        let a = self.asset(request.field("id")?)?;
        let source = self.live(&a)?;
        ensure!(a.n("width", 0) > 0 && !picture(&source), "请选择视频");
        let at = request.range("at", -1, 0, a.n("duration", 0) - 1)?;
        let c = Cancel::new();
        let _permit = self.jobs.enter(Lane::Scrub, &c)?;
        let mut req = self.view_request(&a, &source, at, &c)?;
        req["motion"] = json!(true);
        let (_, jpeg) = self.player.request(req)?;
        ensure!(self.live(&a)? == source, "播放期间素材已变化");
        Ok(V::String(STANDARD.encode(jpeg)))
    }
    pub fn view_frame(&self, a: &V, source: &Path, ms: i64) -> Result<PathBuf> {
        ensure!(a.n("width", 0) > 0 && ms >= 0, "无效的视频时间");
        let at = ms.min((a.n("duration", 1) - 1).max(0));
        let key = view_key(a)?;
        let dir = inside(&self.cache, "frame")?;
        let dest = inside(&self.cache, format!("frame/{key}-{at}.jpg"))?;
        if dest.is_file() {
            return Ok(dest);
        }
        let c = Cancel::new();
        let _permit = self.jobs.enter(Lane::Scrub, &c)?;
        if dest.is_file() {
            return Ok(dest);
        }
        let stage = Stage::tracked(&self.cache, &self.key)?;
        let file = stage.0.join("frame.jpg");
        let mut req = self.view_request(a, source, at, &c)?;
        req["dest"] = json!(file);
        self.player.frame(req)?;
        self.verify()?;
        ensure!(self.live(a)? == source, "取帧期间素材已变化");
        publish(&file, &dest)?;
        let mut entries = fs::read_dir(dir)?
            .flatten()
            .filter_map(|v| {
                let p = v.path();
                if p == dest || p.extension()?.to_str()? != "jpg" || !v.file_type().ok()?.is_file()
                {
                    return None;
                }
                Some((v.metadata().ok()?.modified().ok()?, p))
            })
            .collect::<Vec<_>>();
        if entries.len() >= 48 {
            entries.sort_unstable();
            for (_, p) in entries.into_iter().rev().skip(47) {
                let _ = fs::remove_file(p);
            }
        }
        Ok(dest)
    }
}
