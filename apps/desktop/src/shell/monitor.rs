//! One preview stream per window. Mix in the engine, send PCM straight to
//! the desktop audio server, and report the audible position to the canvas.
//! Never send large sample arrays through the webview or block GTK on audio.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::{
    ffi::{c_char, c_int, c_void},
    ptr::{null, null_mut},
    sync::{mpsc, Weak},
    thread,
};

// libpulse0 is already a desktop dependency. Use its synchronous ABI only
// on the output thread. No microphone, server or device names come from JS.
#[repr(C)]
struct SampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}
#[repr(C)]
struct BufferAttr {
    max: u32,
    target: u32,
    prebuf: u32,
    minreq: u32,
    fragment: u32,
}
#[link(name = "libpulse-simple.so.0", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn pa_simple_new(
        server: *const c_char,
        name: *const c_char,
        direction: c_int,
        device: *const c_char,
        stream: *const c_char,
        sample: *const SampleSpec,
        map: *const c_void,
        attr: *const BufferAttr,
        error: *mut c_int,
    ) -> *mut c_void;
    fn pa_simple_write(s: *mut c_void, data: *const c_void, len: usize, error: *mut c_int)
        -> c_int;
    fn pa_simple_get_latency(s: *mut c_void, error: *mut c_int) -> u64;
    fn pa_simple_drain(s: *mut c_void, error: *mut c_int) -> c_int;
    fn pa_simple_flush(s: *mut c_void, error: *mut c_int) -> c_int;
    fn pa_simple_free(s: *mut c_void);
}
struct Sink(*mut c_void);
impl Drop for Sink {
    fn drop(&mut self) {
        unsafe {
            pa_simple_flush(self.0, null_mut());
            pa_simple_free(self.0)
        }
    }
}
impl Sink {
    fn open(rate: u32) -> Result<Self> {
        // PA_SAMPLE_FLOAT32LE, PA_STREAM_PLAYBACK. The rate scales the
        // source clock for library preview only. Studio mixes at 48 kHz.
        let sample = SampleSpec {
            format: 5,
            rate,
            channels: 2,
        };
        let attr = BufferAttr {
            max: u32::MAX,
            target: rate * 8 / 12,
            prebuf: u32::MAX,
            minreq: u32::MAX,
            fragment: u32::MAX,
        };
        let ptr = unsafe {
            pa_simple_new(
                null(),
                c"Tang Video".as_ptr(),
                1,
                null(),
                c"Preview".as_ptr(),
                &sample,
                null(),
                &attr,
                null_mut(),
            )
        };
        ensure!(!ptr.is_null(), "无法连接系统音频输出，请检查默认播放设备");
        Ok(Self(ptr))
    }
}
pub struct Stream {
    id: String,
    at: i64,
    level: f32,
    volume: f32,
    error: Option<String>,
    last: Instant,
}
type Session = Weak<Mutex<Stream>>;
fn with_live<T>(session: &Session, f: impl FnOnce(&mut Stream) -> T) -> Result<T> {
    let stream = session.upgrade().context("预览已停止")?;
    let mut state = lock(&stream);
    ensure!(
        state.last.elapsed() < Duration::from_secs(6),
        "预览窗口已停止响应"
    );
    Ok(f(&mut state))
}

fn run(session: Session, client: Client, film: V, start: i64, end: i64, rate: u32) -> Result<()> {
    // Pre-fetch at most one block ahead so FFmpeg startup cannot create
    // a gap at every block boundary. A stopped consumer drops the channel.
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(1);
    let producer = session.clone();
    let mix = thread::Builder::new()
        .name("preview-mix".into())
        .spawn(move || -> Result<()> {
            let mut from = start;
            let mut peak = 0.;
            while from < end {
                with_live(&producer, |_| ())?;
                let to = (from + if from == start { 800 } else { 1800 }).min(end);
                let block = client.call(
                    "studio.sound",
                    json!({"film":film,"start":from,"end":to,"peak":peak}),
                )?;
                let data = STANDARD.decode(block["samples"].as_str().context("未收到预览音频")?)?;
                ensure!(
                    data.len() == (to - from) as usize * 48 * 8,
                    "音频采样长度异常"
                );
                peak = block["peak"].as_f64().unwrap_or(0.);
                if tx.send(data).is_err() {
                    break;
                }
                from = to;
            }
            Ok(())
        })?;
    let sink = Sink::open(rate)?;
    let mut written = 0i64;
    for mut bytes in rx {
        for packet in bytes.chunks_mut(8 * (rate / 50) as usize) {
            let volume = with_live(&session, |s| s.volume)?;
            let mut level = 0f32;
            for v in packet.chunks_exact_mut(4) {
                let value = f32::from_le_bytes([v[0], v[1], v[2], v[3]]) * volume;
                level = level.max(value.abs());
                v.copy_from_slice(&value.to_le_bytes());
            }
            let latency = unsafe {
                ensure!(
                    pa_simple_write(sink.0, packet.as_ptr().cast(), packet.len(), null_mut()) >= 0,
                    "系统音频输出已断开"
                );
                pa_simple_get_latency(sink.0, null_mut())
            };
            ensure!(latency != u64::MAX, "无法读取音频时钟");
            written += (packet.len() / 8) as i64;
            let sent = written - (latency.min(10_000_000) as i64 * rate as i64 / 1_000_000);
            with_live(&session, |s| {
                s.at = s.at.max(start + sent / 48).min(end - 1);
                s.level = level;
            })?;
        }
    }
    mix.join()
        .map_err(|_| anyhow::anyhow!("音频混合线程退出"))??;
    ensure!(
        unsafe { pa_simple_drain(sink.0, null_mut()) } >= 0,
        "音频输出中断"
    );
    with_live(&session, |s| {
        s.at = end;
        s.level = 0.;
    })
}

impl Desk {
    pub(super) fn monitor(&self, args: V) -> Result<V> {
        let id = get(&args, "id");
        ensure!(valid_id(id), "无效的预览编号");
        let mut active = lock(&self.monitor);
        let volume = args["volume"].as_f64().unwrap_or(1.);
        ensure!((0.0..=1.0).contains(&volume), "无效音量");
        match get(&args, "op") {
            "start" => {
                let client = self.bound(get(&args, "scope"))?;
                let start = args["start"].as_i64().context("无效播放时间")?;
                let end = args["end"].as_i64().context("无效结束时间")?;
                let speed = args["speed"].as_f64().unwrap_or(1.);
                ensure!(
                    start >= 0 && start < end && end <= 86400000 && (0.5..=2.).contains(&speed),
                    "无效播放范围"
                );
                let film = args["film"].clone();
                let stream = Arc::new(Mutex::new(Stream {
                    id: id.into(),
                    at: start,
                    level: 0.,
                    volume: volume as f32,
                    error: None,
                    last: Instant::now(),
                }));
                let session = Arc::downgrade(&stream);
                thread::Builder::new()
                    .name("preview-output".into())
                    .spawn(move || {
                        if let Err(e) = run(
                            session.clone(),
                            client,
                            film,
                            start,
                            end,
                            (speed * 48000.) as u32,
                        ) {
                            if let Some(s) = session.upgrade() {
                                lock(&s).error = Some(format!("{e:#}"))
                            }
                        }
                    })?;
                *active = Some(stream);
                Ok(V::Null)
            }
            "stop" => {
                active.take_if(|s| lock(s).id == id);
                Ok(V::Null)
            }
            "poll" => {
                let mut s = lock(active.as_ref().context("音频预览已关闭")?);
                ensure!(s.id == id, "当前音频预览已切换");
                s.last = Instant::now();
                s.volume = volume as f32;
                if let Some(e) = &s.error {
                    bail!("{e}")
                }
                Ok(json!({"at":s.at,"level":s.level}))
            }
            _ => bail!("无效播放命令"),
        }
    }
}
