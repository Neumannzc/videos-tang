//! Bounded, per-layer decoding. Reverse windows are capped by bytes. Frame
//! selection uses the original stream clock and the integral of the rate ramp.
use crate::{
    common::*,
    direct,
    graphics::{needs_effects, transition_factor, Gpu, Layer, Painter},
    process::{spawn, ChildGroup},
    render::{count, Encoder, Renderer, Source},
    studio,
};
use std::{
    collections::HashMap,
    io::{self, Read},
    process::{ChildStdout, Stdio},
};

pub(crate) mod reuse;

pub fn gpu_support() -> V {
    match Gpu::open() {
        Some(device) => json!({"available":true,"device":device.1}),
        None => json!({"available":false}),
    }
}
pub fn transition<'a>(row: &[&'a V], pos: usize, at: f64) -> Option<&'a V> {
    let i = row[pos];
    let begin = i.n("start", 0) - i.n("introAt", 0);
    if !matches!(i.s("intro"), "dissolve" | "wipe" | "slide" | "zoom")
        || transition_factor(i, at - i.f("start", 0.), true) >= 1.
    {
        return None;
    }
    let prev = row[..pos].iter().rev().find(|v| v.n("start", 0) < begin)?;
    (prev["kind"] != "text" && studio::at_end(prev) == begin).then_some(*prev)
}
struct Decoder {
    _group: ChildGroup,
    stream: ChildStdout,
    next: i64,
    low: i64,
    reverse: bool,
}
struct Frames {
    clock: Option<crate::clocked::Reader>,
    pub layer: Layer,
    rate: f64,
    index: i64,
    reader: Option<Decoder>,
    last: Option<i64>,
}
impl Frames {
    fn new(r: &Renderer, i: &V, w: usize, h: usize, fps: f64) -> Result<Self> {
        if i["kind"] == "text" {
            return Ok(Self {
                clock: None,
                layer: Layer::text(i, w, h)?,
                rate: fps,
                index: 0,
                reader: None,
                last: None,
            });
        }
        let a = &r.sources.get(i.s("asset")).context("找不到图层素材")?.meta;
        let (width, height) = (a.f("width", 0.), a.f("height", 0.));
        ensure!(width > 0. && height > 0., "视频尺寸无效");
        let zoom = i
            .arr("keys")
            .iter()
            .map(|v| v.f("scale", 100.))
            .fold(i.f("scale", 100.).max(100.), f64::max)
            / 100.;
        let need = (w.max(h) as f64 * zoom).max(1920f64.min(width.max(height)));
        let k = (need / width.max(height))
            .min(1.)
            .min((16777216. / (width * height)).sqrt());
        let mut layer = Layer::empty(
            (width * k).round().max(1.) as usize,
            (height * k).round().max(1.) as usize,
        );
        layer.mask(i)?;
        let rate = if a.f("fps", 0.) > 0. {
            a.f("fps", 0.).clamp(1., 120.)
        } else {
            fps
        };
        let clock = if i["kind"] == "video" && (a.b("variable") || r.scrub) {
            Some(crate::clocked::Reader::open(
                &r.decode,
                &r.sources[i.s("asset")].path,
                a.n("rotation", 0),
            )?)
        } else {
            None
        };
        Ok(Self {
            clock,
            layer,
            rate,
            index: -1,
            reader: None,
            last: None,
        })
    }
    fn open(
        &mut self,
        r: &Renderer,
        src: &Source,
        frame: i64,
        reverse: bool,
        still: bool,
    ) -> Result<()> {
        self.reader.take();
        let cap = (64 * 1048576 / self.layer.pixels.len()).max(1) as i64;
        let low = if reverse {
            (frame - cap + 1).max(0)
        } else {
            frame
        };
        let anchor = if still {
            0
        } else {
            (low - (self.rate * 0.25).ceil() as i64).max(0)
        };
        let mut vf = String::new();
        if !still {
            vf+=&format!("fps={}:start_time=0:round=near:eof_action=pass,trim=start_frame={},setpts=PTS-STARTPTS,",self.rate,low-anchor);
        }
        vf += &format!(
            "scale={}:{}:flags=bicubic,format=bgra",
            self.layer.w, self.layer.h
        );
        if reverse {
            let n = frame - low + 1;
            vf += &format!(",tpad=stop_mode=clone:stop={n},trim=end_frame={n},reverse");
        }
        let mut cmd = r.ff();
        cmd.args(["-protocol_whitelist", "file"]);
        if anchor > 0 {
            cmd.args([
                "-ss",
                &format!("{:.7}", (anchor as f64 / self.rate - 0.00001).max(0.)),
            ]);
        }
        cmd.arg("-i")
            .arg(&src.path)
            .args([
                "-map",
                "0:V:0",
                "-an",
                "-sn",
                "-vf",
                &vf,
                "-threads",
                "1",
                "-fps_mode",
                "passthrough",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut group = spawn(&mut cmd, 0)?;
        let stream = group.0.stdout.take().unwrap();
        self.reader = Some(Decoder {
            _group: group,
            stream,
            next: frame,
            low,
            reverse,
        });
        Ok(())
    }
    fn read(&mut self) -> Result<bool> {
        let rd = self.reader.as_mut().context("解码器未打开")?;
        let mut read = 0;
        while read < self.layer.pixels.len() {
            match rd.stream.read(&mut self.layer.pixels[read..]) {
                Ok(0) => {
                    ensure!(read == 0, "视频帧不完整");
                    let status = rd._group.0.wait()?;
                    ensure!(status.success(), "视频解码失败");
                    return Ok(false);
                }
                Ok(n) => read += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            }
        }
        self.index = rd.next;
        rd.next += if rd.reverse { -1 } else { 1 };
        Ok(true)
    }
    fn show(&mut self, r: &Renderer, i: &V, ms: f64) -> Result<()> {
        if i["kind"] == "text" {
            return Ok(());
        }
        let src = &r.sources[i.s("asset")];
        let still = i["kind"] == "image";
        let reverse = i.b("reverse") && !i.b("freeze") && !still;
        let time = (studio::source(i, ms) - if reverse { 0.001 } else { 0. })
            .clamp(0., src.meta.f("duration", 1.) - 1.);
        if let Some(reader) = self.clock.as_mut() {
            reader.sample(time, &mut self.layer)?;
            return Ok(());
        }
        let k = if still {
            0
        } else {
            ((time * self.rate / 1000. + 1e-7).floor() as i64).min(self.last.unwrap_or(i64::MAX))
        };
        if k == self.index {
            return Ok(());
        }
        let restart = self
            .reader
            .as_ref()
            .is_none_or(|d| reverse && (k < d.low || k > d.next) || !reverse && k < d.next);
        if restart {
            self.open(r, src, k, reverse, still)?;
        }
        let initial = self.index;
        while self.index != k {
            r.cancel.check()?;
            if !self.read()? {
                if self.index >= 0 && !reverse && (!restart || self.index != initial) {
                    self.last = Some(self.index);
                    self.reader.take();
                    break;
                }
                let mut back = self.rate.ceil() as i64;
                loop {
                    let from = (k - back).max(0);
                    self.open(r, src, from, false, still)?;
                    self.index = -1;
                    while self.index < k && self.read()? {}
                    if self.index >= from {
                        self.last = Some(self.index);
                        self.reader.take();
                        break;
                    }
                    ensure!(from > 0, "无可显示的视频帧");
                    back *= 2;
                }
                break;
            }
        }
        if still || i.b("freeze") {
            self.reader.take();
        }
        Ok(())
    }
}
fn tracks(f: &V) -> Vec<Vec<&V>> {
    f.arr("tracks")
        .iter()
        .filter(|t| !t.b("hidden") && t["kind"] != "audio")
        .map(|track| {
            let mut line = f
                .arr("items")
                .iter()
                .filter(|i| i["track"] == track["id"])
                .collect::<Vec<_>>();
            line.sort_by_key(|i| i.n("start", 0));
            line
        })
        .filter(|v| !v.is_empty())
        .collect()
}
fn layers<'a>(rows: &[Vec<&'a V>], at: f64) -> Vec<(&'a V, f64)> {
    let mut v = vec![];
    for row in rows {
        let n = row.partition_point(|i| i.f("start", 0.) <= at);
        if n == 0 {
            continue;
        }
        let i = row[n - 1];
        if at >= studio::at_end(i) as f64 {
            continue;
        }
        if let Some(prev) = transition(row, n - 1, at) {
            v.push((prev, prev.f("length", 1.) - 0.5));
        }
        v.push((i, at - i.f("start", 0.)));
    }
    v
}
/// Record the first output frame with a nonzero contribution from each clip.
/// Replay the same blend masks on transparent pixels, top to bottom. We never
/// retain decoded frames beyond the renderer's normal frame cache. Only frames
/// with a yet-unobserved visual clip incur the extra pass.
struct Visibility {
    first: std::collections::BTreeMap<String, i64>,
    captions: std::collections::BTreeMap<String, [f64; 4]>,
    plane: Layer,
    open: Vec<u8>,
    painter: Painter,
}
impl Visibility {
    fn new(w: usize, h: usize) -> Self {
        Self {
            first: Default::default(),
            captions: Default::default(),
            plane: Layer::empty(w, h),
            open: vec![255; w * h],
            painter: Painter::default(),
        }
    }
    fn observe(
        &mut self,
        n: i64,
        layers: &[(&V, f64)],
        frames: &mut HashMap<String, Frames>,
    ) -> Result<()> {
        for &(i, _) in layers {
            if studio::subtitle(i) && !self.captions.contains_key(i.s("id")) {
                let layer = &frames.get(i.s("id")).context("字幕图层缺失")?.layer;
                self.captions.insert(
                    i.s("id").to_owned(),
                    crate::graphics::caption_bounds(i, layer, self.plane.w, self.plane.h),
                );
            }
        }
        if !layers
            .iter()
            .any(|(i, _)| i["kind"] != "text" && !self.first.contains_key(i.s("id")))
        {
            return Ok(());
        }
        self.open.fill(255);
        for &(item, ms) in layers.iter().rev() {
            let id = item.s("id");
            let layer = &mut frames.get_mut(id).context("检查可见性时缺少画面")?.layer;
            let candidate = item["kind"] != "text" && !self.first.contains_key(id);
            // A blurred background or a flash can block lower layers, but its
            // pixels alone are not evidence of a visible foreground clip.
            let flash = if item["intro"] == "flash" {
                transition_factor(item, ms, true)
            } else {
                1.
            }
            .min(if item["outro"] == "flash" {
                transition_factor(item, item.f("length", 0.) - ms, false)
            } else {
                1.
            });
            let separate = candidate && (item.b("backdrop") || flash < 1.);
            let mut seen = false;
            if separate && flash > 0. {
                let mut front = item.clone();
                front["backdrop"] = json!(false);
                if item["intro"] == "flash" {
                    front["intro"] = json!("cut");
                }
                if item["outro"] == "flash" {
                    front["outro"] = json!("cut");
                }
                self.plane.pixels.fill(0);
                self.painter.overlay(&mut self.plane, layer, &front, ms)?;
                seen = self
                    .open
                    .iter()
                    .zip(self.plane.pixels.chunks_exact(4))
                    .any(|(&alpha, p)| alpha as f64 * p[3] as f64 * flash >= 127.5);
            }
            self.plane.pixels.fill(0);
            self.painter.overlay(&mut self.plane, layer, item, ms)?;
            let mut uncovered = false;
            for (alpha, px) in self.open.iter_mut().zip(self.plane.pixels.chunks_exact(4)) {
                let contribution = (*alpha as u16 * px[3] as u16 + 127) / 255;
                seen |= !separate && contribution > 0;
                *alpha -= contribution as u8;
                uncovered |= *alpha > 0;
            }
            if candidate && seen {
                self.first.insert(id.to_owned(), n);
            }
            if !uncovered {
                break;
            }
        }
        Ok(())
    }
}
struct Composition<'a> {
    visibility: Option<Visibility>,
    r: &'a Renderer,
    rows: Vec<Vec<&'a V>>,
    output: Layer,
    background: [u8; 4],
    painter: Painter,
    frames: HashMap<String, Frames>,
    fps: f64,
    start: f64,
}
impl<'a> Composition<'a> {
    fn new(r: &'a Renderer, f: &'a V, s: &V) -> Result<Self> {
        let [red, green, blue] = studio::color(f.s("background"))?;
        let mut painter = Painter::default();
        let rows = tracks(f);
        if r.gpu && rows.iter().flatten().any(|i| needs_effects(i)) {
            painter.gpu = Gpu::open();
        }
        Ok(Self {
            r,
            rows,
            visibility: s
                .b("recordVisibility")
                .then(|| Visibility::new(s.n("width", 0) as usize, s.n("height", 0) as usize)),
            output: Layer::empty(s.n("width", 0) as usize, s.n("height", 0) as usize),
            background: [blue, green, red, 255],
            painter,
            frames: HashMap::new(),
            fps: s.f("fps", 30.),
            start: s.f("start", 0.),
        })
    }
    fn frame(&mut self, n: i64) -> Result<()> {
        let at = self.start + n as f64 * 1000. / self.fps;
        let layers = layers(&self.rows, at);
        for p in self.output.pixels.chunks_exact_mut(4) {
            p.copy_from_slice(&self.background);
        }
        self.frames
            .retain(|k, _| layers.iter().any(|(i, _)| i.s("id") == k));
        for &(i, ms) in &layers {
            let key = i.s("id");
            if !self.frames.contains_key(key) {
                let frame = Frames::new(self.r, i, self.output.w, self.output.h, self.fps)?;
                let bytes = self
                    .frames
                    .values()
                    .map(|x| x.layer.pixels.len())
                    .sum::<usize>()
                    + frame.layer.pixels.len();
                ensure!(
                    bytes <= 512 * 1048576,
                    "同时显示的高分辨率图层过多，请减少叠加或使用较低分辨率"
                );
                self.frames.insert(key.to_owned(), frame);
            }
            let reader = self.frames.get_mut(key).unwrap();
            reader.show(self.r, i, ms)?;
            self.painter
                .overlay(&mut self.output, &mut reader.layer, i, ms)?;
        }
        if let Some(visibility) = &mut self.visibility {
            visibility.observe(n, &layers, &mut self.frames)?;
        }
        Ok(())
    }
    fn reobserve(&mut self, first: i64, last: i64) -> Result<()> {
        // Cache keys intentionally ignore item IDs. Recheck the
        // first contribution of the current clips, even when the
        // encoded pixels came from another project or revision.
        if self.visibility.is_some() {
            for frame in first..last {
                self.r.cancel.check()?;
                let at = self.start + frame as f64 * 1000. / self.fps;
                if layers(&self.rows, at).iter().any(|(i, _)| {
                    let v = self.visibility.as_ref().unwrap();
                    if i["kind"] == "text" {
                        studio::subtitle(i) && !v.captions.contains_key(i.s("id"))
                    } else {
                        !v.first.contains_key(i.s("id"))
                    }
                }) {
                    self.frame(frame)?;
                }
            }
        }
        self.frames.clear();
        Ok(())
    }
    fn interval(
        &mut self,
        s: &V,
        from: i64,
        to: i64,
        sound: Option<&Path>,
        out: &Path,
        hw: bool,
    ) -> Result<()> {
        let encoder = Encoder::new(self.r, s, "bgra", sound, out, hw, self.r.preview)?;
        self.write_frames(encoder, from, to)
    }
    fn write_frames(&mut self, mut encoder: Encoder, from: i64, to: i64) -> Result<()> {
        for n in from..to {
            self.r.cancel.check()?;
            self.frame(n)?;
            encoder.send(&self.output.pixels, &self.r.cancel)?;
        }
        encoder.finish(&self.r.cancel)
    }
}
fn dependency(item: &V) -> V {
    let mut i = item.clone();
    let o = i.as_object_mut().unwrap();
    for k in [
        "name",
        "id",
        "track",
        "group",
        "asset",
        "gain",
        "duck",
        "silent",
        "fadeIn",
        "fadeOut",
        "fadeInAt",
        "fadeOutAt",
    ] {
        o.remove(k);
    }
    i
}
fn font_signature() -> String {
    use std::os::unix::fs::MetadataExt;
    let mut entries = vec![];
    for dir in ["/usr/share/fonts", "/usr/local/share/fonts", "/etc/fonts"] {
        for e in walkdir::WalkDir::new(dir)
            .follow_links(false)
            .into_iter()
            .flatten()
        {
            if let Ok(m) = e.metadata() {
                entries.push((
                    e.path().to_string_lossy().to_string(),
                    m.ino(),
                    m.len(),
                    m.mtime(),
                    m.mtime_nsec(),
                    m.ctime(),
                    m.ctime_nsec(),
                ));
            }
        }
    }
    entries.sort_unstable();
    sha(serde_json::to_vec(&entries).unwrap())
}
pub fn paint(r: &Renderer, f: &V, s: &V, sound: Option<&Path>, out: &Path, hw: bool) -> Result<V> {
    let mut state = Composition::new(r, f, s)?;
    let start = s.n("start", 0);
    let total = count(s.n("end", 0) - start, state.fps);
    let mut hits = 0;
    let mut segments = 1;
    if r.preview {
        let mut edges = vec![0, total];
        if let Some(row) = state.rows.iter().find(|r| {
            r.iter()
                .any(|x| x["kind"] == "video" || x["kind"] == "image")
        }) {
            for i in row {
                let n = count(i.n("start", 0) - start, state.fps);
                if n > 0 && n < total {
                    edges.push(n)
                }
            }
        }
        edges.sort_unstable();
        edges.dedup();
        if edges.len() > 501 {
            edges = vec![0, total];
        }
        let mut frames = vec![];
        let ffmpeg = hash_file(&r.ffmpeg)?;
        let font = if f.arr("items").iter().any(|i| i["kind"] == "text") {
            font_signature()
        } else {
            String::new()
        };
        let spec = fields(s, &["fps", "width", "height", "codec", "bitrate"]);
        for (n, pair) in edges.windows(2).enumerate() {
            let (first, last) = (pair[0], pair[1]);
            let from = start as f64 + first as f64 * 1000. / state.fps;
            let to = start as f64 + last as f64 * 1000. / state.fps;
            let mut rows = vec![];
            for row in &state.rows {
                let mut used = vec![];
                for (idx, i) in row.iter().enumerate() {
                    if i.f("start", 0.) >= to || (studio::at_end(i) as f64) <= from {
                        continue;
                    }
                    if let Some(p) = transition(row, idx, from.max(i.f("start", 0.))) {
                        used.push(dependency(p));
                    }
                    used.push(dependency(i));
                }
                if !used.is_empty() {
                    rows.push(used);
                }
            }
            let key = sha(serde_json::to_vec(&(
                "composite/2",
                VERSION,
                &ffmpeg,
                &font,
                f.s("background"),
                &spec,
                r.gpu,
                hw,
                start,
                first,
                last,
                rows,
            ))?);
            let hit = direct::cached(r, &key, n, |dest| {
                state.interval(s, first, last, None, dest, hw)
            })?;
            if hit {
                hits += 1;
                state.reobserve(first, last)?;
            }
            frames.push(last - first);
        }
        segments = frames.len();
        direct::join_parts(r, &frames, s, sound, out)?;
    } else {
        state.interval(s, 0, total, sound, out, hw)?;
    }
    let mut stats = json!({"engine":"rust-cairo","segments":segments,"hits":hits,"gpuLayers":state.painter.accelerated,"effectsFallback":state.painter.fallback});
    if let Some(visibility) = state.visibility {
        stats["firstVisibleFrames"] = json!(visibility.first);
        stats["captionBounds"] = json!(visibility.captions);
    }
    Ok(stats)
}
pub fn still(r: &Renderer, f: &V, s: &V, at: i64) -> Result<V> {
    let mut state = Composition::new(r, f, s)?;
    let n = super::render::frame_at(at, s.n("end", 0), state.fps);
    state.frame(n)?;
    let painted = state.start + n as f64 * 1000. / state.fps;
    let regions = layers(&state.rows, painted)
        .into_iter()
        .filter_map(|(i, ms)| {
            let frame = state.frames.get(i.s("id"))?;
            crate::graphics::hit_region(i, &frame.layer, ms, state.output.w, state.output.h)
        })
        .collect::<Vec<_>>();
    let mut cmd = r.ff();
    cmd.args([
        "-f",
        "rawvideo",
        "-pixel_format",
        "bgra",
        "-video_size",
        &format!("{}x{}", state.output.w, state.output.h),
        "-i",
        "pipe:0",
        "-frames:v",
        "1",
        "-threads",
        "1",
        "-q:v",
        "3",
    ])
    .arg(r.dir.join("frame.jpg"));
    crate::process::capture(&mut cmd, &state.output.pixels, &r.cancel, 60, 4096)?;
    Ok(json!({"frame":n,"regions":regions}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transition_uses_split_origin() {
        let mut first = studio::item(&uid(), 0, 1000, None);
        first["kind"] = json!("video");
        let mut second = studio::item(&uid(), 1000, 100, None);
        second["kind"] = json!("video");
        let mut part = studio::item(&uid(), 1100, 500, None);
        part["intro"] = json!("slide");
        part["introAt"] = json!(100);
        let row = vec![&first, &second, &part];
        assert_eq!(transition(&row, 2, 1250.), Some(&first));
        assert!(transition(&row, 2, 1450.).is_none());
    }
}
