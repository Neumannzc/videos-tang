//! Only loaded by a supervised worker. The SQLite owner never maps an ONNX
//! model or receives a decoded video frame from this process.
use crate::{
    common::*,
    process::{isolated, pipe},
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::{
    collections::HashMap,
    ffi::{c_char, c_void, CStr, CString},
    io::Read,
    os::unix::ffi::OsStrExt,
    ptr,
};
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};
unsafe extern "C" {
    fn tang_clip_open(lib: *const c_char, model: *const c_char, gpu: i32) -> *mut c_void;
    fn tang_trace_cuda() -> i32;
    fn tang_launches() -> u64;
    fn tang_memory_init(uuid: *const c_char) -> i32;
    fn tang_gpu_bytes() -> u64;
    fn tang_runtime_check(lib: *const c_char, gpu: i32) -> i32;
    fn tang_clip_close(m: *mut c_void);
    fn tang_clip_run(
        m: *mut c_void,
        n: i32,
        px: *const f32,
        ids: *const i64,
        att: *const i64,
        out: *mut f32,
    ) -> i32;
    fn tang_voice_open(
        lib: *const c_char,
        model: *const c_char,
        tok: *const c_char,
        gpu: i32,
    ) -> *mut c_void;
    fn tang_voice_close(m: *mut c_void);
    fn tang_voice_decode(
        m: *mut c_void,
        pcm: *const f32,
        n: i32,
        text: *mut c_char,
        max: i32,
        times: *mut f32,
        max_stamps: i32,
    ) -> i32;
}
fn gpu() -> bool {
    std::env::var_os("TANG_CUDA_DEVICE").is_some()
}
fn library(name: &str) -> Result<CString> {
    cpath(
        Path::new(&std::env::var_os("TANG_INFERENCE_LIB").context("未安装推理环境")?),
        name,
    )
}
fn verify_launches(before: u64) -> Result<()> {
    ensure!(
        !gpu() || unsafe { tang_launches() } > before,
        "未确认 CUDA 内核执行"
    );
    Ok(())
}
fn cpath(dir: &Path, child: &str) -> Result<CString> {
    let entry = inside(dir, child)?;
    open_regular(&entry)?;
    Ok(CString::new(entry.as_os_str().as_bytes())?)
}
const PLANE: usize = 224 * 224;
const FRAME: usize = PLANE * 3;
struct Clip(*mut c_void);
impl Drop for Clip {
    fn drop(&mut self) {
        unsafe { tang_clip_close(self.0) }
    }
}
impl Clip {
    fn open(dir: &Path, model: &str) -> Result<Self> {
        let lib = library("libonnxruntime.so")?;
        let path = cpath(dir, &format!("{model}.onnx"))?;
        let p = unsafe { tang_clip_open(lib.as_ptr(), path.as_ptr(), gpu() as i32) };
        ensure!(!p.is_null(), "图文推理初始化失败");
        Ok(Self(p))
    }
    fn run(&self, n: usize, pixels: &[f32], ids: &[i64]) -> Result<Vec<Vec<f32>>> {
        ensure!((1..=12).contains(&n), "推理数量无效");
        let mut data = vec![0f32; 512 * n];
        let before = unsafe { tang_launches() };
        let ok = if !pixels.is_empty() {
            ensure!(pixels.len() == FRAME * n, "图像大小无效");
            unsafe {
                tang_clip_run(
                    self.0,
                    n as i32,
                    pixels.as_ptr(),
                    ptr::null(),
                    ptr::null(),
                    data.as_mut_ptr(),
                )
            }
        } else {
            ensure!(ids.len() == 52 * n, "词元数量无效");
            let attention = ids.iter().map(|v| i64::from(*v != 0)).collect::<Vec<_>>();
            unsafe {
                tang_clip_run(
                    self.0,
                    n as i32,
                    ptr::null(),
                    ids.as_ptr(),
                    attention.as_ptr(),
                    data.as_mut_ptr(),
                )
            }
        };
        ensure!(ok == 1, "图文模型运行出错");
        verify_launches(before)?;
        data.chunks_exact(512)
            .map(|v| {
                let l = v.iter().map(|x| x * x).sum::<f32>().sqrt();
                ensure!(l.is_finite() && l > 1e-8, "模型返回无效向量");
                Ok(v.iter().map(|x| x / l).collect())
            })
            .collect()
    }
}
pub fn encode_floats(data: &[f32]) -> String {
    STANDARD.encode(
        data.iter()
            .flat_map(|x| x.to_le_bytes())
            .collect::<Vec<_>>(),
    )
}
pub fn decode_floats(s: &str) -> Result<Vec<f32>> {
    let bytes = STANDARD.decode(s)?;
    ensure!(bytes.len() == 2048, "向量长度无效");
    let v = bytes
        .chunks_exact(4)
        .map(|x| f32::from_le_bytes(x.try_into().unwrap()))
        .collect::<Vec<_>>();
    ensure!(
        v.iter().all(|x| x.is_finite() && x.abs() <= 1.001),
        "无效向量"
    );
    Ok(v)
}
fn words(dir: &Path, queries: &[V]) -> Result<V> {
    let voc = fs::read_to_string(inside(dir, "vocab.txt")?)?;
    let rows = voc.trim_end_matches('\n').split('\n').collect::<Vec<_>>();
    ensure!(rows.len() == 21128 && rows[4344] == "猫", "中文词表不匹配");
    let vocab = rows
        .iter()
        .enumerate()
        .map(|(i, s)| (*s, i as i64))
        .collect::<HashMap<_, _>>();
    let split = regex::Regex::new(r"[a-z0-9]+|[^\s]")?;
    let model = Clip::open(dir, "text")?;
    let mut values = vec![];
    for chunk in queries.chunks(if gpu() { 4 } else { 12 }) {
        let mut ids = vec![];
        for q in chunk {
            let s = q.as_str().context("检索词无效")?;
            let clean = s
                .to_lowercase()
                .nfd()
                .filter(|c| !is_combining_mark(*c))
                .collect::<String>();
            let first = ids.len();
            ids.push(vocab["[CLS]"]);
            for m in split.find_iter(&clean) {
                let w = m.as_str();
                let mut pos = 0;
                let initial = ids.len();
                while pos < w.len() {
                    let mut end = w.len();
                    let mut found = false;
                    while end > pos {
                        let part = if pos == 0 {
                            w[..end].to_owned()
                        } else {
                            format!("##{}", &w[pos..end])
                        };
                        if let Some(&v) = vocab.get(part.as_str()) {
                            ids.push(v);
                            pos = end;
                            found = true;
                            break;
                        }
                        end -= 1;
                        while end > pos && !w.is_char_boundary(end) {
                            end -= 1;
                        }
                    }
                    if !found {
                        ids.truncate(initial);
                        ids.push(vocab["[UNK]"]);
                        break;
                    }
                }
                if ids.len() >= first + 51 {
                    break;
                }
            }
            ids.truncate(first + 51);
            ids.push(vocab["[SEP]"]);
            ids.resize(first + 52, vocab["[PAD]"]);
        }
        for vec in model.run(chunk.len(), &[], &ids)? {
            values.push(encode_floats(&vec));
        }
    }
    Ok(json!(values))
}
struct Voice(*mut c_void);
impl Drop for Voice {
    fn drop(&mut self) {
        unsafe { tang_voice_close(self.0) }
    }
}
impl Voice {
    fn open(dir: &Path) -> Result<Self> {
        let (lib, model, tokens) = (
            library("libsherpa-onnx-c-api.so")?,
            cpath(dir, "model.onnx")?,
            cpath(dir, "tokens.txt")?,
        );
        let p =
            unsafe { tang_voice_open(lib.as_ptr(), model.as_ptr(), tokens.as_ptr(), gpu() as i32) };
        ensure!(!p.is_null(), "语音识别组件初始化失败");
        Ok(Self(p))
    }
    fn recognize(&self, start: i64, pcm: &[f32], duration: i64, items: &mut Vec<V>) -> Result<()> {
        let length = (pcm.len() as f64 / 16.).round() as i64;
        if length < 180 || pcm.iter().all(|x| x.abs() < 0.006) {
            return Ok(());
        }
        ensure!(pcm.len() <= 320000, "音频切片过长");
        let mut text = vec![0 as c_char; 65536];
        let mut stamps = vec![0f32; 4096];
        let before = unsafe { tang_launches() };
        let n = unsafe {
            tang_voice_decode(
                self.0,
                pcm.as_ptr(),
                pcm.len() as i32,
                text.as_mut_ptr(),
                text.len() as i32,
                stamps.as_mut_ptr(),
                stamps.len() as i32,
            )
        };
        ensure!(n >= 0 && n <= stamps.len() as i32, "语音识别出错");
        verify_launches(before)?;
        let recognized = unsafe { CStr::from_ptr(text.as_ptr()) }.to_str()?;
        let marks = regex::Regex::new(r"<\|.*?\|>")?;
        let raw = marks.replace_all(recognized, "");
        let mut chunks = vec![];
        let mut s = String::new();
        for ch in raw.trim().chars() {
            s.push(ch);
            if "，。！？；,!?".contains(ch) || s.chars().count() >= 28 {
                if !s.trim().is_empty() {
                    chunks.push(s.trim().to_string());
                }
                s.clear();
            }
        }
        if !s.trim().is_empty() {
            chunks.push(s.trim().to_string());
        }
        let total = chunks.iter().map(|s| s.chars().count()).sum::<usize>();
        let stamps = stamps[..n as usize]
            .iter()
            .map(|s| (*s * 1000.).round() as i64)
            .collect::<Vec<_>>();
        let mut lo = (stamps.first().copied().unwrap_or(0) - 80).max(0);
        let mut chars = 0;
        for word in chunks {
            let first = chars;
            chars += word.chars().count();
            let fraction = chars as f64 / total as f64;
            let j = (fraction * n as f64).round() as usize;
            let hi = if n == 0 {
                (length as f64 * fraction).round() as i64
            } else {
                stamps
                    .get(j)
                    .copied()
                    .unwrap_or(stamps.last().unwrap() + 360)
            };
            let end = (start + hi.max(lo + 1)).min(duration).min(start + length);
            if end > start + lo {
                // Preserve token onsets instead of attaching the full sentence to every
                // shot it touches. Compound tokens remain together at a cut.
                let mut cue = json!({"start":start+lo,"end":end,"text":word});
                if n > 0 && stamps.windows(2).all(|w| w[0] <= w[1]) {
                    let onsets = (first..chars)
                        .map(|i| {
                            let index = (i * n as usize / total).min(stamps.len() - 1);
                            (start + stamps[index]).clamp(start + lo, end - 1)
                        })
                        .collect::<Vec<_>>();
                    cue["onsets"] = json!(onsets);
                }
                items.push(cue);
            }
            lo = end - start;
        }
        Ok(())
    }
}
fn read_blocks(
    v: &V,
    args: &[&str],
    size: usize,
    mut f: impl FnMut(usize, &[u8]) -> Result<()>,
) -> Result<()> {
    let ff = Path::new(v.field("ff")?);
    let mut cmd = isolated(ff);
    cmd.env(
        "LD_LIBRARY_PATH",
        ff.parent().context("缺少媒体工具")?.join("lib"),
    )
    .args([
        "-nostdin",
        "-v",
        "error",
        "-threads",
        "2",
        "-filter_threads",
        "1",
        "-protocol_whitelist",
        "file",
        "-i",
    ])
    .arg(v.field("file")?)
    .args(args)
    .arg("pipe:1");
    let mut buffer = Vec::with_capacity(size);
    let mut index = 0;
    pipe(&mut cmd, &[], &Cancel::new(), 21600, 0, |mut bytes| {
        while !bytes.is_empty() {
            let n = (size - buffer.len()).min(bytes.len());
            buffer.extend_from_slice(&bytes[..n]);
            bytes = &bytes[n..];
            if buffer.len() == size {
                f(index, &buffer)?;
                buffer.clear();
                index += 1;
            }
        }
        Ok(())
    })?;
    if !buffer.is_empty() {
        f(index, &buffer)?
    }
    Ok(())
}
fn speech(v: &V) -> Result<Vec<V>> {
    let recognizer = Voice::open(Path::new(v.field("voiceDir")?))?;
    let duration = v.n("duration", 0);
    let mut items = vec![];
    let mut lead = vec![];
    let mut pcm = vec![];
    let mut start = 0;
    let mut quiet = 0;
    read_blocks(
        v,
        &[
            "-vn",
            "-map",
            "0:a:0",
            "-af",
            "aresample=16000:async=1:first_pts=0",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-f",
            "s16le",
        ],
        3200,
        |k, data| {
            let buf = data
                .chunks_exact(2)
                .map(|p| i16::from_le_bytes([p[0], p[1]]) as f32 / 32768.)
                .collect::<Vec<_>>();
            let voiced = buf.iter().map(|x| x * x).sum::<f32>() > 0.000012 * buf.len() as f32;
            if pcm.is_empty() && !voiced {
                lead.extend_from_slice(&buf);
                if lead.len() > 4800 {
                    lead.drain(..lead.len() - 4800);
                }
                return Ok(());
            }
            if pcm.is_empty() {
                start = k as i64 * 100 - lead.len() as i64 / 16;
                pcm.append(&mut lead);
            }
            pcm.extend_from_slice(&buf);
            quiet = if voiced { 0 } else { quiet + 1 };
            if quiet >= 6 || pcm.len() >= 288000 || quiet >= 2 && pcm.len() > 160000 {
                recognizer.recognize(start, &pcm, duration, &mut items)?;
                pcm.clear();
                quiet = 0;
                ensure!(items.len() <= 50000, "字幕过多，请分段识别");
            }
            Ok(())
        },
    )?;
    recognizer.recognize(start, &pcm, duration, &mut items)?;
    Ok(items)
}
#[derive(Default)]
struct Frame {
    rgb: Vec<u8>,
    gray: Vec<u8>,
    small: Vec<f32>,
    color: [f64; 3],
    mean: f64,
    detail: f64,
    spread: f64,
    flat: bool,
    dark: bool,
}
impl Frame {
    fn parse(data: &[u8]) -> Self {
        let mut small = vec![0f32; 32 * 32 * 3];
        let mut gray = Vec::with_capacity(PLANE);
        let mut color = [0.; 3];
        let mut color2 = [0.; 3];
        let (mut bright, mut total, mut square) = (0, 0., 0.);
        for (i, p) in data.chunks_exact(3).enumerate() {
            let y = i / 224;
            let x = i % 224;
            let k = (y / 7 * 32 + x / 7) * 3;
            for c in 0..3 {
                small[k + c] += p[c] as f32;
                color[c] += p[c] as f64;
                color2[c] += (p[c] as f64).powi(2);
            }
            let lum = ((19595 * p[0] as u32 + 38470 * p[1] as u32 + 7471 * p[2] as u32 + 32768)
                >> 16) as u8;
            gray.push(lum);
            total += lum as f64;
            square += (lum as f64).powi(2);
            bright += usize::from(lum >= 44);
        }
        small.iter_mut().for_each(|v| *v /= 49.);
        let mut flat = true;
        for i in 0..3 {
            color[i] /= PLANE as f64;
            if color2[i] / PLANE as f64 - color[i] * color[i] >= 9. {
                flat = false
            }
        }
        let (mut sum, mut sum2) = (0i64, 0i64);
        for row in 1..223 {
            for i in row * 224 + 1..row * 224 + 223 {
                let d = 4 * gray[i] as i64
                    - gray[i - 1] as i64
                    - gray[i + 1] as i64
                    - gray[i - 224] as i64
                    - gray[i + 224] as i64;
                sum += d;
                sum2 += d * d;
            }
        }
        let size = 222f64.powi(2);
        let detail = (sum2 as f64 / size - (sum as f64 / size).powi(2)).max(0.);
        let mean = total / PLANE as f64;
        let spread = (square / PLANE as f64 - mean * mean).max(0.).sqrt();
        Self {
            rgb: data.to_vec(),
            gray,
            small,
            color,
            mean,
            detail,
            spread,
            flat,
            dark: mean < 15. && bright * 50 < PLANE,
        }
    }
    fn distance(&self, b: &Self) -> f64 {
        let diff = self
            .small
            .iter()
            .zip(&b.small)
            .map(|(a, b)| (a - b).abs() as f64)
            .sum::<f64>()
            / self.small.len() as f64;
        let color = self
            .color
            .iter()
            .zip(b.color)
            .map(|(a, b)| (a - b).abs())
            .sum::<f64>()
            / 3.;
        (0.72 * diff + 0.28 * color) * 100. / 255.
    }
    fn rank(&self, dt: i64) -> f64 {
        self.detail.sqrt().min(80.)
            + ((255. - self.mean).min(self.mean) / 4.).min(10.)
            + (dt as f64 / 300.).min(4.)
    }
    fn hash(&self) -> String {
        let mut grid = [0u32; 72];
        let mut counts = [0u32; 72];
        for (i, &value) in self.gray.iter().enumerate() {
            let p = i / 224 * 8 / 224 * 9 + i % 224 * 9 / 224;
            grid[p] += value as u32;
            counts[p] += 1;
        }
        for n in 0..72 {
            grid[n] = (grid[n] + counts[n] / 2) / counts[n];
        }
        let mut bits = 0u64;
        for row in grid.chunks(9) {
            for pair in row.windows(2) {
                bits = bits << 1 | u64::from(pair[1] > pair[0])
            }
        }
        format!(
            "{bits:016x}{:02x}{:02x}{:02x}",
            self.color[0] as u8, self.color[1] as u8, self.color[2] as u8
        )
    }
    fn tag(&self) -> String {
        let mut order = [0usize, 1, 2];
        order.sort_by(|a, b| self.color[*b].total_cmp(&self.color[*a]));
        if self.color[order[0]] - self.color[order[2]] > 80. {
            ["纯红色", "纯绿色", "纯蓝色"][order[0]]
        } else if self.dark {
            "黑色背景"
        } else if self.color[order[2]] > 240. {
            "白色背景"
        } else {
            "纯色背景"
        }
        .to_string()
    }
}
struct Labels {
    model: Clip,
    tags: Vec<String>,
    vectors: Vec<Vec<f32>>,
}
impl Labels {
    fn open(v: &V) -> Result<Self> {
        let file = Path::new(v.field("labels")?);
        let labels = read_json(file)?;
        let tags: Vec<String> = serde_json::from_value(labels["tags"].clone())?;
        let vectors: Vec<Vec<f32>> = serde_json::from_value(labels["vectors"].clone())?;
        ensure!(
            tags.len() == 77
                && tags.len() == vectors.len()
                && vectors.iter().all(|v| v.len() == 512),
            "标签词表不完整"
        );
        Ok(Self {
            model: Clip::open(Path::new(v.field("visionDir")?), "vision")?,
            tags,
            vectors,
        })
    }
    fn infer(&self, frames: &mut Vec<Frame>, rows: &mut [V]) -> Result<()> {
        if frames.is_empty() {
            return Ok(());
        }
        let mut pixels = vec![0f32; FRAME * frames.len()];
        let mean = [0.48145466f32, 0.4578275, 0.40821073];
        let dev = [0.26862954f32, 0.2613026, 0.2757771];
        for (n, frame) in frames.iter().enumerate() {
            for ch in 0..3 {
                for (dst, p) in pixels[n * FRAME + ch * PLANE..][..PLANE]
                    .iter_mut()
                    .zip(frame.rgb.chunks_exact(3))
                {
                    *dst = (p[ch] as f32 / 255. - mean[ch]) / dev[ch]
                }
            }
        }
        let out = self.model.run(frames.len(), &pixels, &[])?;
        let start = rows.len() - frames.len();
        for ((frame, vec), row) in frames.drain(..).zip(out).zip(&mut rows[start..]) {
            let mut results = self
                .vectors
                .iter()
                .enumerate()
                .map(|(i, word)| (i, word.iter().zip(&vec).map(|(x, y)| x * y).sum::<f32>()))
                .collect::<Vec<_>>();
            results.sort_by(|a, b| b.1.total_cmp(&a.1));
            let max = results[0];
            let tags = if frame.flat {
                vec![frame.tag()]
            } else {
                results
                    .iter()
                    .take(3)
                    .filter(|(i, r)| {
                        *i == max.0 || *r > max.1 - 0.015 && !self.tags[*i].starts_with('纯')
                    })
                    .map(|(i, _)| self.tags[*i].clone())
                    .collect()
            };
            merge(
                row,
                json!({"tags":tags,"label":tags[0],"score":(max.1*10000.).round()/10000.,"vector":encode_floats(&vec)}),
            );
        }
        Ok(())
    }
}
#[derive(Default)]
struct Scene {
    best: Option<Frame>,
    rank: f64,
    start: i64,
    n: i64,
    delta: f64,
}
impl Scene {
    fn finish(
        &mut self,
        end: i64,
        rows: &mut Vec<V>,
        queue: &mut Vec<Frame>,
        labels: Option<&Labels>,
    ) -> Result<()> {
        let Some(frame) = self.best.take() else {
            return Ok(());
        };
        ensure!(
            rows.len() < 4096 && end > self.start,
            "镜头过多，请分段分析"
        );
        let blur = !frame.dark && frame.detail < 7. && frame.spread > 7.;
        let title = if frame.dark {
            "黑场".into()
        } else if blur {
            "疑似模糊".into()
        } else {
            format!("镜头 {}", rows.len() + 1)
        };
        let r = |x: f64| (x * 100.).round() / 100.;
        rows.push(json!({"start":self.start,"end":end,"tags":[],"label":title,"hash":frame.hash(),"dark":frame.dark,
    "blur":blur,"light":r(frame.mean),"sharpness":r(frame.detail.sqrt()),"motion":r(self.delta/self.n.max(1)as f64)}));
        if let Some(m) = labels {
            queue.push(frame);
            if queue.len() == if gpu() { 3 } else { 6 } {
                m.infer(queue, rows)?;
            }
        }
        *self = Self {
            start: end,
            ..Default::default()
        };
        Ok(())
    }
}
fn video(v: &V) -> Result<Vec<V>> {
    let mut scene = Scene::default();
    let mut rows = vec![];
    let mut previous = None;
    let mut queue = vec![];
    let duration = v.n("duration", 0);
    let fps = if duration >= 600000 { 3 } else { 6 };
    let mut vf = String::new();
    if !v.b("picture") {
        vf.push_str(&format!("fps=fps={fps}:start_time=0:eof_action=pass,"));
    }
    vf.push_str("scale=224:224:flags=area,format=rgb24");
    let labels = if v["visionDir"].is_string() {
        Some(Labels::open(v)?)
    } else {
        None
    };
    read_blocks(
        v,
        &[
            "-map", "0:V:0", "-an", "-vf", &vf, "-threads", "1", "-f", "rawvideo",
        ],
        FRAME,
        |i, data| {
            ensure!(data.len() == FRAME, "解码画面不完整");
            let at = (i as i64 * 1000 + fps / 2) / fps;
            if at >= duration {
                return Ok(());
            }
            let frame = Frame::parse(data);
            if let Some(prev) = previous.as_ref() {
                let delta = frame.distance(prev);
                if at - scene.start >= 300 && duration - at >= 140 && delta >= v.f("threshold", 30.)
                {
                    scene.finish(at, &mut rows, &mut queue, labels.as_ref())?;
                } else {
                    scene.n += 1;
                    scene.delta += delta;
                }
            }
            previous = Some(Frame {
                small: frame.small.clone(),
                color: frame.color,
                ..Default::default()
            });
            let rank = frame.rank(at - scene.start);
            if scene.best.is_none() || rank > scene.rank {
                scene.best = Some(frame);
                scene.rank = rank;
            }
            Ok(())
        },
    )?;
    scene.finish(duration, &mut rows, &mut queue, labels.as_ref())?;
    if let Some(m) = labels {
        m.infer(&mut queue, &mut rows)?;
    }
    ensure!(!rows.is_empty(), "未读取到有效画面");
    Ok(rows)
}
fn analyze(v: &V) -> Result<V> {
    let shots = if v.n("width", 0) > 0 {
        video(v)?
    } else {
        vec![]
    };
    let subtitles = if v["voiceDir"].is_string() {
        speech(v)?
    } else {
        vec![]
    };
    let mut tags: Vec<(String, u32)> = vec![];
    let mut groups = [0; 6];
    if v["visionDir"].is_string() {
        let labels = read_json(Path::new(v.field("labels")?))?;
        for shot in &shots {
            for tag in shot.arr("tags").iter().filter_map(V::as_str) {
                if let Some(pos) = tags.iter_mut().find(|e| e.0 == tag) {
                    pos.1 += 1;
                } else {
                    tags.push((tag.into(), 1));
                }
            }
            if let Some(n) = labels
                .arr("tags")
                .iter()
                .position(|tag| tag == &shot["label"])
            {
                groups[match n {
                    0..=10 => 0,
                    11..=29 => 1,
                    30..=37 => 2,
                    38..=47 => 3,
                    48..=55 => 4,
                    _ => 5,
                }] += 1;
            }
        }
    }
    tags.sort_by_key(|v| std::cmp::Reverse(v.1));
    let tags = tags.into_iter().take(8).map(|v| v.0).collect::<Vec<_>>();
    let cat = if shots.is_empty() {
        "音频"
    } else if let Some((i, _)) = groups
        .iter()
        .enumerate()
        .filter(|(_, n)| **n > 0)
        .max_by_key(|v| v.1)
    {
        ["城市", "自然", "人物", "生活", "运动", "内容"][i]
    } else {
        "未分类"
    };
    Ok(json!({"shots":shots,"subtitles":subtitles,"tags":tags,"category":cat}))
}
// A fixed workload measures the inference backend, excluding media decoding.
// Return per-pass times so the client can show a measured range.
fn probe(v: &V) -> Result<V> {
    let dir = Path::new(v.field("dir")?);
    let start = Instant::now();
    let mut samples = Vec::new();
    let rounds = if v.b("benchmark") { 3 } else { 1 };
    let (load, units) = if v.s("op") == "vision" {
        let model = Clip::open(dir, "vision")?;
        let load = start.elapsed().as_secs_f64();
        let batch = if v.b("benchmark") { 3 } else { 1 };
        let data = (0..FRAME * batch)
            .map(|n| ((n * 37 % 251) as f32 - 125.) / 73.)
            .collect::<Vec<_>>();
        for _ in 0..rounds {
            let now = Instant::now();
            model.run(batch, &data, &[])?;
            samples.push(now.elapsed().as_secs_f64());
        }
        drop(model);
        words(dir, &[json!("城市街道")])?;
        (load, batch)
    } else {
        let model = Voice::open(dir)?;
        let load = start.elapsed().as_secs_f64();
        let seconds = if v.b("benchmark") { 6 } else { 1 };
        let pcm = (0..seconds * 16000)
            .map(|n| (n as f32 * 0.077).sin() * 0.18)
            .collect::<Vec<_>>();
        for _ in 0..rounds {
            let now = Instant::now();
            model.recognize(0, &pcm, seconds as i64 * 1000, &mut Vec::new())?;
            samples.push(now.elapsed().as_secs_f64());
        }
        (load, seconds)
    };
    Ok(json!({"load":load,"units":units,"samples":samples}))
}

pub fn worker() -> Result<()> {
    let mut buf = vec![];
    std::io::stdin()
        .lock()
        .take(4194304)
        .read_to_end(&mut buf)?;
    let v: V = serde_json::from_slice(&buf)?;
    let peak = Arc::new(AtomicU64::new(0));
    if let Ok(uuid) = std::env::var("TANG_CUDA_DEVICE") {
        ensure!(unsafe { tang_trace_cuda() } == 1, "CUDA 运行验证不可用");
        if unsafe { tang_memory_init(CString::new(uuid)?.as_ptr()) } == 1 {
            let memory = peak.clone();
            std::thread::spawn(move || loop {
                memory.fetch_max(unsafe { tang_gpu_bytes() }, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(40));
            });
        }
    }
    let r = match v.field("op")? {
        "analyze" => analyze(&v)?,
        "text" => words(Path::new(v.field("dir")?), v.arr("queries"))?,
        "voice" | "vision" => probe(&v)?,
        "runtime" => {
            let lib = library("libsherpa-onnx-c-api.so")?;
            ensure!(
                unsafe { tang_runtime_check(lib.as_ptr(), v.b("cuda") as i32) } == 1,
                "推理环境依赖不完整"
            );
            json!(true)
        }
        _ => bail!("推理请求类型无效"),
    };
    let rss = fs::read_to_string("/proc/self/status")?
        .lines()
        .find_map(|l| {
            l.strip_prefix("VmHWM:")?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
        .unwrap_or(0)
        * 1024;
    let mem = peak.load(Ordering::Relaxed);
    serde_json::to_writer(
        std::io::stdout().lock(),
        &json!({"result":r,"peakRam":rss,"peakVram":(mem>0).then_some(mem),"launches":unsafe{tang_launches()}}),
    )?;
    Ok(())
}
