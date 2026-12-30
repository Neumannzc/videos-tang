//! All final publication is performed by the catalog owner. A supervised Rust
//! worker gets only a frozen plan and writes into that attempt's private stage.
use crate::{
    audio,
    common::*,
    process::{self, capture, isolated},
    studio,
    task::Lane,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    os::unix::io::AsRawFd,
    process::{ChildStdin, Command, Stdio},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Source {
    pub path: PathBuf,
    pub meta: V,
}
#[derive(Serialize, Deserialize)]
pub struct Renderer {
    pub ffmpeg: PathBuf,
    pub dir: PathBuf,
    pub cache: PathBuf,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub final_receipts: HashMap<String, String>,
    pub sources: HashMap<String, Source>,
    pub preview: bool,
    pub gpu: bool,
    pub decode: PathBuf,
    pub scrub: bool,
    #[serde(skip)]
    pub cancel: Cancel,
}
pub struct Output {
    pub file: PathBuf,
    pub media: V,
    pub encoder: String,
    pub engine: String,
    pub message: String,
    pub stats: V,
}
pub fn count(ms: i64, fps: f64) -> i64 {
    ((ms as f64 * fps / 1000. - 1e-7).ceil() as i64).max(0)
}
// Times in the editor are rounded to integer milliseconds. Snap an exact
// frame boundary back to its index without advancing an arbitrary seek.
pub fn frame_at(ms: i64, end: i64, fps: f64) -> i64 {
    ((((ms as f64 + 0.500001) * fps / 1000.).floor() as i64).min(count(end, fps) - 1)).max(0)
}
pub fn fit_filter(c: &V, fit: &str, w: i64, h: i64) -> String {
    let (x, y) = (c.f("left", 0.), c.f("top", 0.));
    let (dx, dy) = (100. - x - c.f("right", 0.), 100. - y - c.f("bottom", 0.));
    let mut vf = if dx < 100. || dy < 100. {
        format!("crop=iw*{dx}/100:ih*{dy}/100:iw*{x}/100:ih*{y}/100:exact=1,")
    } else {
        String::new()
    };
    vf+=&match fit{
  "contain"=>format!("scale={w}:{h}:force_original_aspect_ratio=decrease:flags=bicubic,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2"),
  "cover"=>format!("scale={w}:{h}:force_original_aspect_ratio=increase:flags=bicubic,crop={w}:{h}"),
  _=>format!("scale={w}:{h}:flags=bicubic")
 };
    vf + ",setsar=1"
}
fn visual(codec: &str) -> bool {
    matches!(codec, "h264" | "hevc")
}
pub fn encoder(codec: &str, hw: bool) -> &'static str {
    match (codec, hw) {
        ("hevc", true) => "hevc_nvenc",
        (_, true) => "h264_nvenc",
        ("hevc", false) => "libx265",
        _ => "libx264",
    }
}
fn suffix(codec: &str) -> &'static str {
    match codec {
        "aac" => "m4a",
        "mp3" => "mp3",
        "wav" => "wav",
        _ => "mp4",
    }
}
pub fn audio_args(cmd: &mut Command, s: &V) {
    if s["codec"] == "wav" {
        cmd.args(["-c:a", "pcm_s16le"]);
    } else {
        cmd.args([
            "-c:a",
            if s["codec"] == "mp3" {
                "libmp3lame"
            } else {
                "aac"
            },
            "-b:a",
            &format!("{}k", s.n("audioBitrate", 192)),
        ]);
    }
}
pub fn maps(cmd: &mut Command, s: &V, sound: Option<&Path>) {
    if let Some(sound) = sound {
        audio::raw(cmd)
            .arg("-i")
            .arg(sound)
            .args(["-map", "0:V:0", "-map", "1:a:0"]);
        audio_args(cmd, s);
    } else {
        cmd.args(["-map", "0:V:0", "-an"]);
    }
}
pub fn video_args(cmd: &mut Command, s: &V, hw: bool, preview: bool) {
    codec_args(cmd, s, hw, preview);
    cmd.args(["-movflags", "+faststart"]);
}
fn codec_args(cmd: &mut Command, s: &V, hw: bool, preview: bool) {
    let hevc = s["codec"] == "hevc";
    cmd.args([
        "-c:v",
        encoder(s.s("codec"), hw),
        "-threads",
        if preview { "3" } else { "5" },
        "-pix_fmt",
        "yuv420p",
        "-preset",
        if hw {
            if preview {
                "p2"
            } else {
                "p4"
            }
        } else if preview {
            "ultrafast"
        } else {
            "veryfast"
        },
    ]);
    if hevc {
        if !hw {
            cmd.args(["-x265-params", "pools=3:frame-threads=2:log-level=error"]);
        }
        cmd.args(["-tag:v", "hvc1"]);
    }
    if s.f("bitrate", 0.) > 0. {
        cmd.args(["-b:v", &format!("{}M", s.f("bitrate", 0.))]);
    } else if hw {
        cmd.args(["-rc", "vbr", "-cq", "19", "-b:v", "0"]);
    } else {
        cmd.args(["-crf", if hevc { "21" } else { "18" }]);
    }
    if preview {
        cmd.args(["-bf", "0", "-g", "120", "-video_track_timescale", "90000"]);
    }
}
pub struct Encoder {
    child: process::ChildGroup,
    input: Option<ChildStdin>,
    log: PathBuf,
    start: Instant,
}
impl Encoder {
    pub fn new(
        r: &Renderer,
        s: &V,
        pix: &str,
        audio: Option<&Path>,
        file: &Path,
        hw: bool,
        preview: bool,
    ) -> Result<Self> {
        let mut cmd = Self::input(r, s, pix, audio);
        video_args(&mut cmd, s, hw, preview);
        Self::start(r, cmd, file)
    }

    /// Encode a contiguous run of independent final segments in one NVENC
    /// session. The segment muxer uses frame numbers, not rounded durations.
    pub(crate) fn nvenc_segments(r: &Renderer, s: &V, first: usize, cuts: &[i64]) -> Result<Self> {
        let mut cmd = Self::input(r, s, "bgra", None);
        codec_args(&mut cmd, s, true, false);
        let step = *cuts.first().context("缺少视频段边界")?;
        let frames = cuts
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        cmd.args([
            "-forced-idr",
            "1",
            "-force_key_frames",
            &format!("expr:gte(n,n_forced*{step})"),
            "-f",
            "segment",
            "-segment_start_number",
            &first.to_string(),
            "-segment_frames",
            &frames,
            "-reset_timestamps",
            "1",
            "-segment_format",
            "mp4",
            "-segment_format_options",
            "movflags=+faststart",
        ]);
        // Renderer::ff sets the working directory. Keep user path characters
        // (especially percent signs) out of the muxer's filename template.
        Self::start(r, cmd, Path::new("part_%05d.mp4"))
    }

    fn input(r: &Renderer, s: &V, pix: &str, audio: Option<&Path>) -> Command {
        let mut cmd = r.ff();
        cmd.args([
            "-f",
            "rawvideo",
            "-pix_fmt",
            pix,
            "-s:v",
            &format!("{}x{}", s.n("width", 0), s.n("height", 0)),
            "-r",
            &s.f("fps", 0.).to_string(),
            "-i",
            "pipe:0",
        ]);
        maps(&mut cmd, s, audio);
        cmd
    }

    fn start(r: &Renderer, mut cmd: Command, file: &Path) -> Result<Self> {
        let log = r.dir.join(format!("encoder-{}.log", uid()));
        cmd.arg(file)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(File::create(&log)?);
        let mut child = process::spawn(&mut cmd, 0)?;
        let input = child.0.stdin.take().unwrap();
        process::nonblock(input.as_raw_fd())?;
        Ok(Self {
            child,
            input: Some(input),
            log,
            start: Instant::now(),
        })
    }
    fn fail(&self) -> anyhow::Error {
        let mut buf = vec![];
        if let Ok(fd) = open_regular(&self.log) {
            let _ = fd.take(1600).read_to_end(&mut buf);
        }
        anyhow!("编码失败 {}", String::from_utf8_lossy(&buf).trim())
    }
    pub fn send(&mut self, mut data: &[u8], c: &Cancel) -> Result<()> {
        let f = self.input.as_mut().context("编码器已结束")?;
        let mut e = libc::pollfd {
            fd: f.as_raw_fd(),
            events: libc::POLLOUT,
            revents: 0,
        };
        while !data.is_empty() {
            c.check()?;
            ensure!(self.start.elapsed().as_secs() < 21600, "渲染超时");
            match f.write(data) {
                Ok(n) if n > 0 => data = &data[n..],
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => unsafe {
                    libc::poll(&mut e, 1, 160);
                },
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                _ => return Err(self.fail()),
            }
        }
        Ok(())
    }
    pub fn finish(mut self, c: &Cancel) -> Result<()> {
        self.input.take();
        loop {
            c.check()?;
            if let Some(status) = self.child.0.try_wait()? {
                if !status.success() {
                    return Err(self.fail());
                }
                return Ok(());
            }
            ensure!(self.start.elapsed().as_secs() < 21600, "编码超时");
            std::thread::sleep(Duration::from_millis(3));
        }
    }
}
impl Renderer {
    pub fn ff(&self) -> Command {
        let mut cmd = isolated(&self.ffmpeg);
        cmd.env("LD_LIBRARY_PATH", self.ffmpeg.parent().unwrap().join("lib"))
            .current_dir(&self.dir)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-hide_banner",
                "-n",
                "-threads",
                "2",
                "-filter_threads",
                "2",
                "-filter_complex_threads",
                "3",
            ]);
        cmd
    }
    fn start(&self, f: &V, s: &V, hw: bool) -> Result<V> {
        let from = s.n("start", 0);
        let to = s.n("end", 0);
        let codec = s.s("codec");
        let (audio, hit) = self.mix(f, from, to)?;
        let out = self.dir.join(format!("render.{}", suffix(codec)));
        if !visual(codec) {
            let path = audio.context("区间内没有已启用的音轨")?;
            let mut cmd = self.ff();
            audio::raw(&mut cmd).arg("-i").arg(path);
            audio_args(&mut cmd, s);
            capture(cmd.arg(&out), &[], &self.cancel, 14400, 65536)?;
            return Ok(json!({"engine":"audio","encoder":codec,"frames":0}));
        }
        let mut report = json!({"encoder":encoder(codec,hw),"frames":count(to-from,s.f("fps",30.)),"audioHits":hit,"hits":0,"segments":0});
        let plan = crate::direct::plan(self, f, s)?;
        if !self.preview && s.b("reuse") {
            let meta = crate::composite::reuse::video(
                self,
                f,
                s,
                plan.as_deref(),
                audio.as_deref(),
                &out,
                hw,
            )?;
            merge(&mut report, meta);
            return Ok(report);
        }
        let direct = if let Some(ref parts) = plan {
            let res = if self.preview {
                crate::direct::preview(self, parts, s, audio.as_deref(), &out, hw)
            } else {
                crate::direct::export(self, parts, s, audio.as_deref(), &out, hw)
            };
            match res {
                Ok(meta) => {
                    merge(&mut report, meta);
                    true
                }
                Err(error) => {
                    self.cancel.check()?;
                    if out.exists() {
                        fs::remove_file(&out)?;
                    }
                    report["fallback"] =
                        json!(format!("{error:#}").chars().take(380).collect::<String>());
                    false
                }
            }
        } else {
            false
        };
        if !direct {
            let meta = crate::composite::paint(self, f, s, audio.as_deref(), &out, hw)?;
            merge(&mut report, meta);
        }
        Ok(report)
    }
}
pub fn worker() -> Result<()> {
    let mut buf = vec![];
    io::stdin()
        .lock()
        .take(64 * 1024 * 1024)
        .read_to_end(&mut buf)?;
    let mut data: V = serde_json::from_slice(&buf)?;
    drop(buf);
    if data["op"] == "gpu" {
        serde_json::to_writer(io::stdout().lock(), &crate::composite::gpu_support())?;
        return Ok(());
    }
    let r: Renderer = serde_json::from_value(data["renderer"].take())?;
    let f = &data["film"];
    let s = &data["settings"];
    studio::validate(f)?;
    studio::settings(f, s)?;
    if r.scrub {
        let stats = crate::composite::still(&r, f, s, data.n("at", 0))?;
        serde_json::to_writer(io::stdout().lock(), &stats)?;
        return Ok(());
    }
    let out = r.start(f, s, data.b("hw"))?;
    serde_json::to_writer(io::stdout().lock(), &out)?;
    Ok(())
}
fn execute(data: &V, c: &Cancel) -> Result<V> {
    let mut cmd = isolated("/proc/self/exe");
    cmd.arg("--render");
    let mut out = Vec::new();
    let still = data["renderer"].b("scrub");
    let limit = if data.b("hw") || data["op"] == "gpu" || data["renderer"].b("gpu") {
        0
    } else {
        4096
    };
    process::pipe(
        &mut cmd,
        &serde_json::to_vec(data)?,
        c,
        if still { 90 } else { 21600 },
        limit,
        |b| {
            ensure!(out.len() + b.len() <= 2 * 1024 * 1024, "渲染结果异常");
            out.extend_from_slice(b);
            Ok(())
        },
    )?;
    Ok(serde_json::from_slice(&out)?)
}

impl Engine {
    pub fn detect_gpu(&self, force: bool, c: &Cancel) -> Result<V> {
        let bin = PathBuf::from(self.runtime.ff("ffmpeg", c)?.get_program());
        let mut cache = lock(&self.gpu);
        if let Some((ff, data)) = &*cache {
            if !force && ff == &bin {
                return Ok(data.clone());
            }
        }
        let test = |codec: &str| -> Result<bool> {
            let mut cmd = self.ffmpeg(c)?;
            let result = capture(
                cmd.args([
                    "-f",
                    "lavfi",
                    "-i",
                    "color=s=320x240:r=24",
                    "-frames:v",
                    "3",
                    "-c:v",
                    encoder(codec, true),
                    "-pix_fmt",
                    "yuv420p",
                    "-f",
                    "null",
                    "-",
                ]),
                &[],
                c,
                14,
                4096,
            );
            c.check()?;
            Ok(result.is_ok())
        };
        let graphics = execute(&json!({"op":"gpu"}), c).unwrap_or_default();
        let data = json!({"h264":test("h264")?,"hevc":test("hevc")?,"effects":graphics.b("available"),"device":graphics["device"]});
        *cache = Some((bin, data.clone()));
        Ok(data)
    }
    fn renderer(&self, f: &V, s: &V, dir: &Path, preview: bool, c: &Cancel) -> Result<Renderer> {
        studio::validate(f)?;
        let (from, to) = (s.n("start", 0), s.n("end", 0));
        let visuals = visual(s.s("codec"));
        let mut refs = HashMap::new();
        let mut include = |i: &V| -> Result<()> {
            if i.s("asset").is_empty() {
                return Ok(());
            }
            let key = id(i.s("asset"))?;
            if !refs.contains_key(key) {
                let a = self.asset(key)?;
                let path = self.live(&a)?;
                let mut meta = fields(
                    &a,
                    &[
                        "file",
                        "sha",
                        "id",
                        "duration",
                        "width",
                        "height",
                        "codec",
                        "fps",
                        "audio",
                        "frames",
                        "variable",
                        "rotation",
                        "frameRate",
                        "timeBase",
                    ],
                );
                if a["variable"].is_null() && i["kind"] == "video" {
                    merge(&mut meta, self.probe(&path, c)?);
                }
                refs.insert(key.to_owned(), Source { path, meta });
            }
            studio::validate_source(i, &refs[key].meta)
        };
        for t in f.arr("tracks") {
            let mut row = f
                .arr("items")
                .iter()
                .filter(|i| i["track"] == t["id"])
                .collect::<Vec<_>>();
            row.sort_by_key(|i| i.n("start", 0));
            for (index, &i) in row.iter().enumerate() {
                if studio::at_end(i) <= from || i.n("start", 0) >= to || i["kind"] == "text" {
                    continue;
                }
                if visuals && !t.b("hidden") && t["kind"] == "video" {
                    include(i)?;
                    if let Some(prior) =
                        crate::composite::transition(&row, index, from.max(i.n("start", 0)) as f64)
                    {
                        include(prior)?;
                    }
                } else if !t.b("muted")
                    && t.f("gain", 100.) > 0.
                    && !i.b("silent")
                    && !i.b("freeze")
                    && i["kind"] != "image"
                    && self.any_asset(i.s("asset"))?.b("audio")
                {
                    include(i)?;
                }
            }
        }
        let reuse = !preview && s.b("reuse");
        // Direct export remains possible when the optional cache is unavailable.
        let cache = if preview || reuse {
            let root = inside(&self.cache, "segments")?;
            mkdir(&root)?;
            root
        } else {
            self.cache.join("segments")
        };
        Ok(Renderer {
            ffmpeg: PathBuf::from(self.runtime.ff("ffmpeg", c)?.get_program()),
            dir: dir.to_owned(),
            cache,
            final_receipts: if reuse {
                self.final_receipts()?
            } else {
                HashMap::new()
            },
            sources: refs,
            preview,
            gpu: false,
            decode: self.runtime.resources.join("libtangdecode.so"),
            scrub: false,
            cancel: c.clone(),
        })
    }
    // Keep at most one in-flight request of each kind per window. A newer
    // seek supersedes any queued request or worker, even across IPC connections.
    pub fn monitor(&self, kind: &str, a: &V) -> Result<V> {
        let window = if a["window"].is_null() {
            "local"
        } else {
            id(a.s("window"))?
        };
        let key = format!("{kind}/{window}");
        let ticket = uid();
        let cancel = Cancel::new();
        {
            let mut active = lock(&self.monitors);
            if let Some((_, prev)) = active.remove(&key) {
                prev.stop(2);
            }
            if a.b("stop") {
                return Ok(V::Null);
            }
            active.insert(key.clone(), (ticket.clone(), cancel.clone()));
        }
        let result = if kind == "previews" {
            self.preview_cache(a, &cancel)
        } else if kind == "silence" {
            self.silence_scan(a, &cancel)
        } else {
            self.monitor_frame(kind, a, &ticket, &cancel)
        };
        let mut active = lock(&self.monitors);
        if active.get(&key).is_some_and(|x| x.0 == ticket) {
            active.remove(&key);
        }
        cancel.check()?;
        result
    }
    fn monitor_frame(&self, kind: &str, a: &V, key: &str, c: &Cancel) -> Result<V> {
        let still = kind == "scrub";
        let f = &a["film"];
        studio::validate(f)?;
        let len = studio::duration(f);
        let at = a.range("at", 0, 0, len)?.min(len - 1);
        let end = if still {
            len
        } else {
            (at + a.range("length", 10000, 1, 30000)?).min(len)
        };
        let res = a.range("resolution", 960, 64, 1600)?;
        let ratio = (res as f64 / f.f("width", 1.).max(f.f("height", 1.))).min(1.);
        let even = |prop: &str| ((f.f(prop, 0.) * ratio / 2.).round() as i64 * 2).max(64);
        let s = studio::settings(
            f,
            &json!({"width":even("width"),"height":even("height"),"start":if still{0}else{at},"end":end}),
        )?;
        let _slot = self
            .jobs
            .enter(if still { Lane::Scrub } else { Lane::Monitor }, c)?;
        let stage = Stage::tracked(&self.cache, &self.key)?;
        let (file, stats, ext, max) = if still {
            let fps = s.f("fps", 30.);
            let n = frame_at(at, len, fps);
            let ms = (n as f64 * 1000. / fps).floor() as i64;
            let mut r = self.renderer(
                f,
                &json!({"start":ms,"end":ms+1,"codec":"h264"}),
                &stage.0,
                false,
                c,
            )?;
            r.scrub = true;
            let stats = execute(&json!({"renderer":r,"film":f,"settings":s,"at":at}), c)?;
            (stage.0.join("frame.jpg"), stats, "jpg", 32)
        } else {
            let out = self.render(f, &s, &stage.0, true, c)?;
            (out.file, out.stats, "mp4", 3)
        };
        c.check()?;
        self.verify()?;
        let dest = inside(&self.cache, format!("scrub/{key}.{ext}"))?;
        publish(&file, &dest)?;
        let mut items = fs::read_dir(dest.parent().unwrap())?
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if p == dest
                    || p.extension()?.to_str()? != ext
                    || id(p.file_stem()?.to_str()?).is_err()
                    || !e.file_type().ok()?.is_file()
                {
                    return None;
                }
                Some((e.metadata().ok()?.modified().ok()?, p))
            })
            .collect::<Vec<_>>();
        items.sort_unstable();
        for (_, path) in items.into_iter().rev().skip(max - 1) {
            let _ = fs::remove_file(path);
        }
        Ok(
            json!({"id":key,"at":at,"end":end,"width":s["width"],"height":s["height"],"stats":stats}),
        )
    }
    pub fn sound(&self, a: &V) -> Result<V> {
        let start = a.range("start", -1, 0, 86400000)?;
        let end = a.range("end", -1, start + 1, start + 6000)?;
        let mut peak = a.f("peak", 0.);
        ensure!((0.0..=1e7).contains(&peak), "峰值参数无效");
        let c = Cancel::new();
        let _slot = self.jobs.enter(Lane::Thumbnail, &c)?;
        let f = &a["film"];
        let r = self.renderer(
            f,
            &json!({"start":start,"end":end,"codec":"wav"}),
            &self.cache,
            false,
            &c,
        )?;
        let samples = r.mix_block(&r.sounds(f, start, end)?, start, end, &mut peak)?;
        Ok(json!({"samples":crate::inference::encode_floats(&samples),"peak":peak}))
    }
    pub fn render(
        &self,
        f: &V,
        settings: &V,
        dir: &Path,
        preview: bool,
        c: &Cancel,
    ) -> Result<Output> {
        if !preview
            && settings.b("reuse")
            && matches!(settings.name("codec", "h264"), "h264" | "hevc")
        {
            return self.render_reusable(f, settings, dir, c);
        }
        self.render_once(f, settings, dir, preview, c)
    }
    pub(crate) fn render_once(
        &self,
        f: &V,
        settings: &V,
        dir: &Path,
        preview: bool,
        c: &Cancel,
    ) -> Result<Output> {
        let mut s = studio::settings(f, settings)?;
        if settings.b("recordVisibility") {
            s["recordVisibility"] = json!(true);
        }
        let mut r = self.renderer(f, &s, dir, preview, c)?;
        let codec = s.s("codec");
        let av = visual(codec);
        let can_gpu = av && s["device"] != "cpu";
        let support = if can_gpu {
            self.detect_gpu(false, c)?
        } else {
            V::Null
        };
        let hw = support.b(codec) && !preview;
        r.gpu = support.b("effects");
        let out = dir.join(format!("render.{}", suffix(codec)));
        let mut fallback = av && s["device"] == "nvenc" && !support.b(codec);
        let mut reason = None;
        let size = (s.n("end", 0) - s.n("start", 0)) as u64;
        ensure!(
            free(dir)
                > 8 * 1048576
                    + size
                        * (if r.sources.values().any(|v| v.meta.b("audio")) {
                            384
                        } else {
                            0
                        })
                    + size * (s.f("bitrate", 0.).max(0.4) * 125.) as u64,
            "空间不足，请更换目标目录"
        );
        let start = Instant::now();
        let mut meta = match execute(&json!({"renderer":r,"film":f,"settings":s,"hw":hw}), c) {
            Ok(v) => v,
            Err(e) if (hw || r.gpu) && !s.b("reuse") => {
                c.check()?;
                fallback = true;
                reason = Some(format!("{e:#}"));
                r.gpu = false;
                for p in [&out, &dir.join("mix.pcm")] {
                    if p.is_file() {
                        fs::remove_file(p)?;
                    }
                }
                execute(&json!({"renderer":r,"film":f,"settings":s,"hw":false}), c)?
            }
            Err(e) => return Err(e),
        };
        let media = self.probe(&out, c)?;
        let expected = count(size as i64, s.f("fps", 30.));
        if av {
            ensure!(
                media["width"] == s["width"]
                    && media["height"] == s["height"]
                    && media["codec"] == codec,
                "输出尺寸或编码与设置不符"
            );
            ensure!(
                media.n("frames", -1) == expected,
                "输出帧数不符，应为 {expected} 帧，实际为 {} 帧",
                media.n("frames", -1)
            );
        }
        if !r.sounds(f, s.n("start", 0), s.n("end", 0))?.is_empty() {
            ensure!(media.b("audio"), "输出音轨缺失");
        }
        ensure!(
            ((media.n("duration", 0) - size as i64).abs() as f64)
                < 180f64.max(1000. / s.f("fps", 30.) + 65.),
            "输出时长不符"
        );
        for (key, source) in &r.sources {
            let a = self.asset(key)?;
            ensure!(
                a["sha"] == source.meta["sha"] && self.verified(&a, c)? == source.path,
                "导出期间原素材已变化"
            );
        }
        meta["ms"] = json!(start.elapsed().as_millis() as u64);
        if fallback {
            meta["gpuFallback"] = json!(true);
            meta["deviceError"] = json!(reason);
        }
        let engine = meta.s("engine").to_string();
        let encoder = meta.s("encoder").to_string();
        let message = format!(
            "{}{} · {} · {:.2} 秒",
            if fallback {
                "GPU 不可用，已回退 CPU · "
            } else {
                ""
            },
            engine,
            encoder,
            media.f("duration", 0.) / 1000.
        );
        if preview {
            self.prune_segments(2 * 1024u64.pow(3))?;
        }
        Ok(Output {
            file: out,
            media,
            engine,
            encoder,
            message,
            stats: meta,
        })
    }
    pub(crate) fn prune_segments(&self, budget: u64) -> Result<()> {
        let root = inside(&self.cache, "segments")?;
        let mut size = 0;
        let mut items = vec![];
        for entry in fs::read_dir(root)?.flatten() {
            if !entry.file_type().is_ok_and(|m| m.is_file()) {
                continue;
            }
            let m = entry.metadata()?;
            size += m.len();
            items.push((m.modified()?, m.len(), entry.path()));
        }
        if size > budget {
            items.sort();
            for (_, n, p) in items {
                if size <= budget * 9 / 10 {
                    break;
                }
                if fs::remove_file(p).is_ok() {
                    size -= n
                }
            }
        }
        Ok(())
    }
    pub fn export_film(&self, input: &V, c: &Cancel) -> Result<V> {
        let dir = if input.s("folder").is_empty() {
            self.path("exports")?
        } else {
            self.checked_destination(input)?
        };
        let stage = if input.s("folder").is_empty() {
            Stage::tracked(&dir, &self.key)?
        } else {
            Stage::new(&dir)?
        };
        let f = &input["film"];
        let out = self.render(f, &input["settings"], &stage.0, false, c)?;
        if !out.stats.b("verifiedReuse") {
            self.decode_check(&out.file, c)?;
        }
        let target = allocate(&dir, input["settings"].s("name"), &ext(&out.file))?;
        c.check()?;
        self.verify()?;
        if !input.s("folder").is_empty() {
            self.checked_destination(input)?;
        }
        publish(&out.file, &target)?;
        Ok(
            json!({"path":target,"film":f["id"],"name":target.file_name().unwrap_or_default().to_string_lossy(),"message":format!("{} · 工程版本 {}",out.message,f["revision"]),"stats":out.stats}),
        )
    }
}
