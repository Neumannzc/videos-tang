use crate::{common::*, studio};
use std::ffi::{c_char, c_void, CStr, CString};
unsafe extern "C" {
    fn tang_text(
        data: *mut u8,
        w: i32,
        h: i32,
        text: *const c_char,
        family: *const c_char,
        style: *const f64,
        colors: *const u8,
        metrics: *mut i32,
    ) -> i32;
    fn tang_mask(
        data: *mut u8,
        w: i32,
        h: i32,
        mode: i32,
        params: *const f64,
        points: *const f64,
        n: i32,
    ) -> i32;
    fn tang_paint(
        dest: *mut u8,
        w: i32,
        h: i32,
        src: *mut u8,
        sw: i32,
        sh: i32,
        matrix: *const f64,
    ) -> i32;
    fn tang_effect_open(name: *mut c_char, len: i32) -> *mut c_void;
    fn tang_effect_close(handle: *mut c_void);
    fn tang_effect_run(
        handle: *mut c_void,
        src: *const u8,
        base: *const u8,
        out: *mut u8,
        matrix: *const f32,
        count: usize,
    ) -> i32;
}
pub struct Gpu(*mut c_void, pub String);
impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe { tang_effect_close(self.0) }
    }
}
impl Gpu {
    pub fn open() -> Option<Self> {
        let mut name = vec![0 as c_char; 512];
        let ptr = unsafe { tang_effect_open(name.as_mut_ptr(), name.len() as i32) };
        if ptr.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(name.as_ptr()) }
            .to_string_lossy()
            .to_string();
        let test = Self(ptr, s);
        let mut result = [0u8; 4];
        let mut m = matrix(&V::Null);
        m[13] = 0.5;
        if !test.apply(
            &[120, 30, 234, 255],
            Some(&[6, 24, 0, 255]),
            &mut result,
            &m,
        ) || result != [63, 27, 117, 255]
        {
            return None;
        }
        Some(test)
    }
    fn apply(&self, input: &[u8], base: Option<&[u8]>, out: &mut [u8], mat: &[f32; 14]) -> bool {
        if input.len() != out.len() || base.is_some_and(|b| b.len() != out.len()) {
            return false;
        }
        unsafe {
            tang_effect_run(
                self.0,
                input.as_ptr(),
                base.map_or(std::ptr::null(), |b| b.as_ptr()),
                out.as_mut_ptr(),
                mat.as_ptr(),
                input.len() / 4,
            ) == 1
        }
    }
}
#[derive(Default)]
pub struct Painter {
    pub gpu: Option<Gpu>,
    pub accelerated: usize,
    pub fallback: bool,
    work: Vec<u8>,
    secondary: Vec<u8>,
    blurred: Vec<u8>,
}
pub struct Layer {
    pub pixels: Vec<u8>,
    pub w: usize,
    pub h: usize,
    pub stencil: Option<Vec<u8>>,
    metrics: [i32; 3],
}
fn bool_num(v: bool) -> f64 {
    if v {
        1.
    } else {
        0.
    }
}
impl Layer {
    pub fn empty(w: usize, h: usize) -> Self {
        Self {
            pixels: vec![0; w * h * 4],
            w,
            h,
            stencil: None,
            metrics: [0; 3],
        }
    }
    pub fn text(i: &V, w: usize, h: usize) -> Result<Self> {
        let mut layer = Self::empty(w, h);
        let s = &i["style"];
        let family = CString::new(match s.s("font") {
            "serif" => "Noto Serif CJK SC,Noto Serif CJK JP,WenQuanYi Micro Hei,serif",
            "wen" => "WenQuanYi Micro Hei,Noto Sans CJK SC,Noto Sans CJK JP,sans-serif",
            "mono" => "DejaVu Sans Mono,WenQuanYi Micro Hei,monospace",
            _ => "Noto Sans CJK SC,WenQuanYi Micro Hei,Noto Sans CJK JP,sans-serif",
        })?;
        let style = [
            s.f("size", 5.),
            s.f("box", 0.),
            s.f("stroke", 0.),
            bool_num(s.b("bold")),
            bool_num(s.b("italic")),
            bool_num(s.b("shadow")),
            match s.s("align") {
                "left" => 0.,
                "right" => 2.,
                _ => 1.,
            },
        ];
        let mut colors = vec![];
        for k in ["color", "edge", "background"] {
            colors.extend_from_slice(&studio::color(s.s(k))?)
        }
        let text = CString::new(i.s("text"))?;
        ensure!(
            unsafe {
                tang_text(
                    layer.pixels.as_mut_ptr(),
                    w as i32,
                    h as i32,
                    text.as_ptr(),
                    family.as_ptr(),
                    style.as_ptr(),
                    colors.as_ptr(),
                    layer.metrics.as_mut_ptr(),
                )
            } == 1,
            "文字绘制失败"
        );
        Ok(layer)
    }
    pub fn mask(&mut self, i: &V) -> Result<()> {
        let mask = &i["mask"];
        let mode = match mask.s("type") {
            "rect" => 1,
            "circle" => 2,
            "polygon" => 3,
            _ => return Ok(()),
        };
        let c = &i["crop"];
        let w = self.w;
        let h = self.h;
        let (l, t) = (c.f("left", 0.), c.f("top", 0.));
        let (dx, dy) = (
            (100. - l - c.f("right", 0.)) / 100.,
            (100. - t - c.f("bottom", 0.)) / 100.,
        );
        let vals = [
            l + dx * mask.f("cx", 50.),
            t + dy * mask.f("cy", 50.),
            dx * mask.f("w", 0.),
            dy * mask.f("h", 0.),
        ];
        let mut points = vec![];
        for p in mask.arr("points") {
            points.extend([
                l + dx * p[0].as_f64().unwrap_or(0.),
                t + dy * p[1].as_f64().unwrap_or(0.),
            ]);
        }
        let mut raw = vec![0u8; w * h * 4];
        ensure!(
            unsafe {
                tang_mask(
                    raw.as_mut_ptr(),
                    w as i32,
                    h as i32,
                    mode,
                    vals.as_ptr(),
                    points.as_ptr(),
                    (points.len() / 2) as i32,
                )
            } == 1,
            "蒙版生成失败"
        );
        let radius = (w as f64 * dx).min(h as f64 * dy) * mask.f("soft", 0.) / 200.;
        if radius > 0. {
            blur(&mut raw, w, h, radius, &mut vec![]);
        }
        let inverse = mask.b("invert");
        self.stencil = Some(
            raw.chunks_exact(4)
                .map(|p| if inverse { 255 - p[3] } else { p[3] })
                .collect(),
        );
        Ok(())
    }
}
fn product(a: [f32; 9], b: [f32; 9]) -> [f32; 9] {
    let mut v = [0.; 9];
    for n in 0..9 {
        for k in 0..3 {
            v[n] += a[n / 3 * 3 + k] * b[k * 3 + n % 3];
        }
    }
    v
}
fn matrix(g: &V) -> [f32; 14] {
    let l = g.f("light", 0.) as f32 / 100. + 1.;
    let c = g.f("contrast", 0.) as f32 / 100. + 1.;
    let s = g.f("saturation", 100.) as f32 / 100.;
    let (sin, cos) = (g.f("hue", 0.) as f32).to_radians().sin_cos();
    let (r, b, d) = (0.213f32, 0.715f32, 0.072f32);
    let sat = [
        r + (1. - r) * s,
        b - b * s,
        d - d * s,
        r - r * s,
        b + (1. - b) * s,
        d - d * s,
        r - r * s,
        b - b * s,
        d + (1. - d) * s,
    ];
    let hue = [
        r + cos * (1. - r) - sin * r,
        b - cos * b - sin * b,
        d - cos * d + sin * (1. - d),
        r - cos * r + sin * 0.143,
        b + cos * (1. - b) + sin * 0.140,
        d - cos * d - sin * 0.283,
        r - cos * r - sin * (1. - r),
        b - cos * b + sin * b,
        d + cos * (1. - d) + sin * d,
    ];
    let mut out = [0f32; 14];
    for (i, v) in product(hue, sat).into_iter().enumerate() {
        out[i] = v * l * c;
    }
    out[9] = 127.5 * (1. - c);
    out[10] = g.f("shadows", 0.) as f32 * 0.85;
    out[11] = g.f("highlights", 0.) as f32 * 0.85;
    out[12] = g.f("warmth", 0.) as f32 * 0.56;
    out[13] = 1.;
    out
}
fn neutral(g: &V) -> bool {
    g.f("saturation", 100.) == 100.
        && [
            "light",
            "hue",
            "contrast",
            "warmth",
            "shadows",
            "highlights",
            "blur",
        ]
        .iter()
        .all(|k| g.f(k, 0.) == 0.)
}
pub(super) fn needs_effects(i: &V) -> bool {
    i["kind"] == "image" || (i["kind"] == "video" && !neutral(&i["grade"]))
}
fn grade(input: &[u8], dest: &mut [u8], m: &[f32; 14]) {
    for (p, q) in input.chunks_exact(4).zip(dest.chunks_exact_mut(4)) {
        let val = |j: usize| {
            (p[2] as f32 * m[j] + p[1] as f32 * m[j + 1] + p[0] as f32 * m[j + 2] + m[9])
                .clamp(0., 255.)
        };
        let (r, g, b) = (val(0), val(3), val(6));
        let light = (0.213 * r + 0.715 * g + 0.072 * b) / 255.;
        let bias = (1. - light).powi(2) * m[10] + light * light * m[11];
        let a = p[3] as f32 / 255.;
        q[2] = ((r + bias + m[12]).clamp(0., 255.) * a + 0.5) as u8;
        q[1] = ((g + bias).clamp(0., 255.) * a + 0.5) as u8;
        q[0] = ((b + bias - m[12]).clamp(0., 255.) * a + 0.5) as u8;
        q[3] = p[3];
    }
}
fn pass(src: &[u8], dst: &mut [u8], w: usize, h: usize, radius: usize) {
    let count = (radius * 2 + 1) as u32;
    for y in 0..h {
        let line = &src[y * w * 4..][..w * 4];
        let mut acc = [0u32; 4];
        for k in 0..4 {
            acc[k] = line[k] as u32 * (radius + 1) as u32;
        }
        for i in 1..=radius {
            for ch in 0..4 {
                acc[ch] += line[i.min(w - 1) * 4 + ch] as u32;
            }
        }
        for x in 0..w {
            let (left, right) = (
                x.saturating_sub(radius) * 4,
                (x + radius + 1).min(w - 1) * 4,
            );
            let target = (x * h + y) * 4;
            for ch in 0..4 {
                dst[target + ch] = ((acc[ch] + count / 2) / count) as u8;
                acc[ch] = acc[ch] + line[right + ch] as u32 - line[left + ch] as u32;
            }
        }
    }
}
fn blur(input: &mut [u8], w: usize, h: usize, sigma: f64, tmp: &mut Vec<u8>) {
    if sigma < 0.45 {
        return;
    }
    tmp.resize(w * h * 4, 0);
    for i in 0..3 {
        let r = (sigma + i as f64 / 3.).floor().max(1.) as usize;
        pass(input, tmp, w, h, r);
        pass(tmp, input, h, w, r);
    }
}
pub fn transition_factor(i: &V, ms: f64, enter: bool) -> f64 {
    let (off, span) = if enter {
        ("introAt", "introMs")
    } else {
        ("outroAt", "outroMs")
    };
    let n = i.f("length", 0.);
    let len = if i[off].is_null() {
        n.min(i.f(span, 1.))
    } else {
        i.f(span, 1.)
    };
    ((ms + i.f(off, 0.)) / len).clamp(0., 1.)
}
fn transform(i: &V, ms: f64, w: usize, h: usize, layer: &Layer) -> [f64; 15] {
    let (w, h) = (w as f64, h as f64);
    let (sw, sh) = (layer.w as f64, layer.h as f64);
    let (mut left, mut right, mut zoom, mut flash, mut shift) = (0.0f64, w, 1., 0.0f64, 0.);
    let val = |k, d| studio::tween(i, ms, k, d);
    let mut alpha = val("opacity", 100.) / 100.;
    for (mode, t, dir) in [
        (i.s("intro"), transition_factor(i, ms, true), 1.),
        (
            i.s("outro"),
            transition_factor(i, i.f("length", 0.) - ms, false),
            -1.,
        ),
    ] {
        if t >= 1. {
            continue;
        }
        match mode {
            "fade" | "dissolve" => alpha *= t,
            "slide" => shift += dir * (1. - t) * w,
            "zoom" => {
                zoom *= 0.65 + 0.35 * t;
                alpha *= t
            }
            "flash" => flash = flash.max(1. - t),
            "wipe" => {
                if dir > 0. {
                    right = right.min(w * t)
                } else {
                    left = left.max(w * (1. - t))
                }
            }
            _ => {}
        }
    }
    let scale = val("scale", 100.) * zoom / 100.;
    let c = &i["crop"];
    let sx = sw * c.f("left", 0.) / 100.;
    let sy = sh * c.f("top", 0.) / 100.;
    let dx = sw - sx - sw * c.f("right", 0.) / 100.;
    let dy = sh - sy - sh * c.f("bottom", 0.) / 100.;
    let factor = if i["fit"] == "cover" {
        (w / dx).max(h / dy)
    } else {
        (w / dx).min(h / dy)
    };
    let (dw, dh) = if i["fit"] == "stretch" {
        (w, h)
    } else {
        (dx * factor, dy * factor)
    };
    [
        left,
        right,
        w * (0.5 + val("x", 0.) / 100.) + shift,
        h * (0.5 + val("y", 0.) / 100.),
        val("angle", 0.).to_radians(),
        if i.b("flipX") { -scale } else { scale },
        if i.b("flipY") { -scale } else { scale },
        dw,
        dh,
        sx,
        sy,
        dx,
        dy,
        alpha,
        flash,
    ]
}
fn paint(dest: &mut Layer, pixels: &mut [u8], w: usize, h: usize, m: &[f64; 15]) -> Result<()> {
    ensure!(
        pixels.len() == w * h * 4 && dest.pixels.len() == dest.w * dest.h * 4,
        "合成缓冲区大小异常"
    );
    ensure!(
        unsafe {
            tang_paint(
                dest.pixels.as_mut_ptr(),
                dest.w as i32,
                dest.h as i32,
                pixels.as_mut_ptr(),
                w as i32,
                h as i32,
                m.as_ptr(),
            )
        } == 1,
        "画面合成失败"
    );
    Ok(())
}
impl Painter {
    pub fn overlay(&mut self, dest: &mut Layer, layer: &mut Layer, i: &V, ms: f64) -> Result<()> {
        let (w, h) = (dest.w, dest.h);
        let (sw, sh) = (layer.w, layer.h);
        let t = transform(i, ms, w, h, layer);
        let g = &i["grade"];
        if i.b("backdrop") && i["kind"] != "text" {
            // The large blur is equivalent to a low-pass. Downsample before filtering
            // to bound the intermediate memory and bandwidth on UHD inputs.
            let (dw, dh) = ((sw / 6).max(1), (sh / 6).max(1));
            self.secondary.resize(dw * dh * 4, 0);
            for y in 0..dh {
                for x in 0..dw {
                    let n = (y * dw + x) * 4;
                    let p = (y * sh / dh * sw + x * sw / dw) * 4;
                    for ch in 0..3 {
                        self.secondary[n + ch] = (layer.pixels[p + ch] as f32 * 0.7) as u8;
                    }
                    self.secondary[n + 3] = 255;
                }
            }
            let k = (w as f64 / dw as f64).max(h as f64 / dh as f64) * 1.18;
            blur(
                &mut self.secondary,
                dw,
                dh,
                (h as f64 / 28.).max(3.) / k,
                &mut self.blurred,
            );
            paint(
                dest,
                &mut self.secondary,
                dw,
                dh,
                &[
                    t[0],
                    t[1],
                    w as f64 / 2.,
                    h as f64 / 2.,
                    0.,
                    1.,
                    1.,
                    dw as f64 * k,
                    dh as f64 * k,
                    0.,
                    0.,
                    dw as f64,
                    dh as f64,
                    t[13],
                    0.,
                ],
            )?;
        }
        // A plain video already has host pixels in the right colour space.
        // Keep those on the host instead of uploading two layers and reading
        // back an identity transform on every frame.
        if i["kind"] == "text" || (!needs_effects(i) && layer.stencil.is_none()) {
            return paint(dest, &mut layer.pixels, sw, sh, &t);
        }
        let mut coeff = matrix(g);
        let over = sw == w
            && sh == h
            && t[0] == 0.
            && t[1] == w as f64
            && t[2] == w as f64 / 2.
            && t[3] == h as f64 / 2.
            && t[4] == 0.
            && t[5] == 1.
            && t[6] == 1.
            && t[7] == w as f64
            && t[8] == h as f64
            && t[11] == sw as f64
            && t[12] == sh as f64
            && t[14] == 0.
            && layer.stencil.is_none()
            && g.f("blur", 0.) == 0.;
        if over {
            coeff[13] = t[13] as f32;
        }
        self.work.resize(layer.pixels.len(), 0);
        let mut device = false;
        if let Some(gpu) = &self.gpu {
            if !neutral(g) || over {
                if gpu.apply(
                    &layer.pixels,
                    if over { Some(&dest.pixels) } else { None },
                    &mut self.work,
                    &coeff,
                ) {
                    self.accelerated += 1;
                    device = true;
                    if over {
                        std::mem::swap(&mut self.work, &mut dest.pixels);
                        return Ok(());
                    }
                } else {
                    self.fallback = true;
                    self.gpu = None;
                }
            }
        }
        if !device {
            if neutral(g) && i["kind"] != "image" {
                if layer.stencil.is_none() {
                    return paint(dest, &mut layer.pixels, sw, sh, &t);
                }
                self.work.copy_from_slice(&layer.pixels);
            } else {
                grade(&layer.pixels, &mut self.work, &coeff);
            }
        }
        blur(
            &mut self.work,
            sw,
            sh,
            g.f("blur", 0.) * sh as f64 / 1080.,
            &mut self.blurred,
        );
        if let Some(mask) = layer.stencil.as_ref() {
            for (p, &m) in self.work.chunks_exact_mut(4).zip(mask) {
                for u in p.iter_mut() {
                    *u = ((*u as u32 * m as u32 + 127) / 255) as u8;
                }
            }
        }
        paint(dest, &mut self.work, sw, sh, &t)
    }
}
fn lettering(layer: &Layer) -> (usize, usize, usize, usize) {
    let (mut l, mut t, mut r, mut b) = (layer.w, layer.h, 0, 0);
    for (y, line) in layer.pixels.chunks_exact(layer.w * 4).enumerate() {
        for (x, pixel) in line.chunks_exact(4).enumerate() {
            if pixel[3] > 16 {
                l = l.min(x);
                t = t.min(y);
                r = r.max(x + 1);
                b = b.max(y + 1);
            }
        }
    }
    (l, t, r, b)
}

/// The monitor must pick the same objects as the frame just rendered. Supply
/// the origin and two axes of the painted rectangle in normalized coordinates,
/// preserving rotation and reflection. A wipe additionally clips in screen space.
pub fn hit_region(i: &V, layer: &Layer, ms: f64, w: usize, h: usize) -> Option<V> {
    let m = transform(i, ms, w, h, layer);
    if m[14] >= 1. {
        return Some(json!({"flash":true}));
    }
    if m[13] <= 0. || m[1] <= m[0] {
        return None;
    }
    let (mut l, mut t, mut r, mut b) = (m[9], m[10], m[9] + m[11], m[10] + m[12]);
    if i["kind"] == "text" {
        let (x0, y0, x1, y1) = lettering(layer);
        l = l.max(x0 as f64);
        t = t.max(y0 as f64);
        r = r.min(x1 as f64);
        b = b.min(y1 as f64);
        if r <= l || b <= t {
            return None;
        }
    }
    let (sin, cos) = m[4].sin_cos();
    let (w, h) = (w as f64, h as f64);
    let dx = m[7] * m[5];
    let dy = m[8] * m[6];
    let x = ((l - m[9]) / m[11] - 0.5) * dx;
    let y = ((t - m[10]) / m[12] - 0.5) * dy;
    let u = (r - l) * dx / m[11];
    let v = (b - t) * dy / m[12];
    Some(json!({
        "id":i["id"],"clip":[m[0]/w,m[1]/w],"metrics":layer.metrics,
        "axes":[(m[2]+cos*x-sin*y)/w,(m[3]+sin*x+cos*y)/h,
                cos*u/w,sin*u/h,-sin*v/w,cos*v/h]
    }))
}

/// Geometry of the rendered lettering (including stroke, shadow and box)
/// at the midpoint and authored keyframes. Use the painter's transform,
/// not character count. Bounds are normalized to the output dimensions.
pub fn caption_bounds(item: &V, layer: &Layer, w: usize, h: usize) -> [f64; 4] {
    let (l, t, r, b) = lettering(layer);
    let mut bounds = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut plain = item.clone();
    plain["intro"] = json!("cut");
    plain["outro"] = json!("cut");
    for at in std::iter::once(item.f("length", 0.) / 2.)
        .chain(item.arr("keys").iter().map(|k| k.f("at", 0.)))
    {
        let m = transform(&plain, at, w, h, layer);
        if m[13] <= 0. || l >= r || t >= b {
            continue;
        }
        let (sin, cos) = m[4].sin_cos();
        for (x, y) in [(l, t), (r, t), (l, b), (r, b)] {
            let sx = ((x as f64 - m[9]) / m[11] - 0.5) * m[7] * m[5];
            let sy = ((y as f64 - m[10]) / m[12] - 0.5) * m[8] * m[6];
            let x = (m[2] + cos * sx - sin * sy) / w as f64;
            let y = (m[3] + sin * sx + cos * sy) / h as f64;
            bounds[0] = bounds[0].min(x);
            bounds[1] = bounds[1].min(y);
            bounds[2] = bounds[2].max(x);
            bounds[3] = bounds[3].max(y);
        }
    }
    if bounds[0] > bounds[2] {
        [0.; 4]
    } else {
        bounds
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn font() {
        let mut t = studio::item(&uid(), 0, 1000, None);
        t["text"] = json!("江边日落 123 abc");
        let layer = Layer::text(&t, 640, 360).unwrap();
        assert!(layer.pixels.chunks_exact(4).filter(|p| p[3] > 0).count() > 450)
    }
    #[test]
    fn gaussian() {
        let mut p = vec![99; 8 * 16 * 4];
        blur(&mut p, 8, 16, 5., &mut vec![]);
        assert!(p.iter().all(|x| *x == 99))
    }
    #[test]
    fn neutral_matrix() {
        let mut out = [0; 4];
        grade(&[23, 194, 253, 255], &mut out, &matrix(&V::Null));
        assert_eq!(out, [23, 194, 253, 255])
    }
}
