//! The sample clock stays continuous across cuts. Each checkpoint stores the
//! previous block's ducking envelope and is valid only for matching inputs.
use crate::{common::*, process::capture, render::Renderer, studio};
use std::io::Write;

pub struct Sound<'a> {
    item: &'a V,
    gain: f64,
    path: &'a Path,
    length: f64,
}
fn b(v: &[u8], k: usize) -> f64 {
    f32::from_le_bytes(v[k * 4..k * 4 + 4].try_into().unwrap()) as f64
}
fn source(dt: f64, length: f64, v: f64, end: f64, offset: f64, reverse: bool) -> f64 {
    let d = dt.clamp(0., length);
    let n = d * (v + 0.5 * (end - v) * d / length);
    offset
        + if reverse {
            0.5 * (v + end) * length - n
        } else {
            n
        }
}
pub fn raw(cmd: &mut std::process::Command) -> &mut std::process::Command {
    cmd.args(["-f", "f32le", "-ar", "48000", "-ac", "2"])
}
pub fn bytes(samples: &[f32]) -> Vec<u8> {
    samples.iter().flat_map(|n| n.to_le_bytes()).collect()
}
impl Renderer {
    pub fn sounds<'a>(&'a self, f: &'a V, from: i64, to: i64) -> Result<Vec<Sound<'a>>> {
        let mut sounds = vec![];
        for i in f.arr("items") {
            if i.b("silent")
                || i.b("freeze")
                || i.s("asset").is_empty()
                || i["kind"] == "image"
                || i.n("start", 0) >= to
                || studio::at_end(i) <= from
            {
                continue;
            }
            let t = f
                .arr("tracks")
                .iter()
                .find(|t| t["id"] == i["track"])
                .context("引用的轨道不存在")?;
            if t.b("muted") || t.f("gain", 0.) == 0. {
                continue;
            }
            let Some(a) = self.sources.get(i.s("asset")) else {
                continue;
            };
            if !a.meta.b("audio") {
                continue;
            }
            sounds.push(Sound {
                item: i,
                gain: t.f("gain", 100.) / 100.,
                path: &a.path,
                length: a.meta.f("duration", 0.),
            });
        }
        Ok(sounds)
    }
    pub fn mix_block(
        &self,
        rows: &[Sound],
        from: i64,
        to: i64,
        peak: &mut f64,
    ) -> Result<Vec<f32>> {
        ensure!(to > from && to - from <= 6000, "音频采样区间无效");
        let n = (to - from) as usize * 48;
        let mut main = vec![0f32; 2 * n];
        let mut bed = vec![0f32; 2 * n];
        for row in rows {
            self.cancel.check()?;
            let i = row.item;
            let origin = i.n("start", 0);
            let (start, end) = (origin.max(from), studio::at_end(i).min(to));
            if start >= end {
                continue;
            }
            let first = studio::source(i, (start - origin) as f64);
            let last = studio::source(i, (end - origin) as f64);
            let lo = first.min(last).max(0.);
            let hi = (first.max(last) + 2.).min(row.length);
            if hi <= lo {
                continue;
            }
            let mut cmd = self.ff();
            cmd.args([
                "-protocol_whitelist",
                "file",
                "-ss",
                &format!("{:.7}", lo / 1000.),
                "-i",
            ])
            .arg(row.path)
            .args([
                "-t",
                &format!("{:.7}", (hi - lo) / 1000.),
                "-map",
                "0:a:0",
                "-vn",
                "-af",
                "aresample=48000:async=1:first_pts=0",
            ]);
            let data = capture(
                raw(&mut cmd).arg("pipe:1"),
                &[],
                &self.cancel,
                120,
                20 * 1024 * 1024,
            )?;
            let out = if i.b("duck") { &mut bed } else { &mut main };
            let at = (start - from) as usize * 48;
            let stop = (end - from) as usize * 48;
            let length = i.f("length", 1.);
            let v = i.f("speed", 1.);
            let ramp = i.f("endSpeed", 1.);
            let offset = i.f("offset", 0.);
            let reverse = i.b("reverse");
            let in_ms = i.f("fadeIn", 0.);
            let out_ms = i.f("fadeOut", 0.);
            let in_at = i.f("fadeInAt", 0.);
            let out_at = i.f("fadeOutAt", 0.);
            let mut gain = 0.;
            for sample in at..stop {
                let dt = (from - origin) as f64 + sample as f64 / 48.;
                if (sample - at).is_multiple_of(48) {
                    gain = row.gain * studio::tween(i, dt, "gain", 100.) / 100.;
                }
                let mut factor = 1.0f64;
                if in_ms > 0. {
                    factor = factor.min((dt + in_at) / in_ms);
                }
                if out_ms > 0. {
                    factor = factor.min((length - dt + out_at) / out_ms);
                }
                let pos = ((source(dt, length, v, ramp, offset, reverse) - lo) * 48.
                    - if reverse { 1. } else { 0. })
                .max(0.);
                let k = pos as usize * 2;
                if k + 1 >= data.len() / 4 {
                    continue;
                }
                for ch in 0..2 {
                    let a = b(&data, k + ch);
                    let z = if k + ch + 2 < data.len() / 4 {
                        b(&data, k + ch + 2)
                    } else {
                        a
                    };
                    out[2 * sample + ch] += ((a + (z - a) * pos.fract()) * gain * factor) as f32;
                }
            }
        }
        for j in 0..n {
            let top = main[j * 2].abs().max(main[j * 2 + 1].abs()) as f64;
            *peak = top.max(*peak * 0.9998);
            let factor = (1. - 0.78 * ((*peak - 0.012) / 0.06).clamp(0., 1.)) as f32;
            for p in j * 2..j * 2 + 2 {
                main[p] = (main[p] + bed[p] * factor).clamp(-1., 1.);
            }
        }
        Ok(main)
    }
    pub fn mix(&self, f: &V, from: i64, to: i64) -> Result<(Option<PathBuf>, usize)> {
        let rows = self.sounds(f, from, to)?;
        if rows.is_empty() {
            return Ok((None, 0));
        }
        let path = self.dir.join("mix.pcm");
        let mut out = File::options().create_new(true).write(true).open(&path)?;
        let mut peak = 0.0f64;
        let mut reused = 0;
        for start in (from..to).step_by(6000) {
            let end = to.min(start + 6000);
            let active = rows
                .iter()
                .filter(|r| r.item.n("start", 0) < end && studio::at_end(r.item) > start)
                .collect::<Vec<_>>();
            let cached = if self.preview {
                let parts = active
                    .iter()
                    .map(|row| {
                        let mut v = fields(
                            row.item,
                            &[
                                "sha",
                                "length",
                                "offset",
                                "speed",
                                "endSpeed",
                                "reverse",
                                "gain",
                                "keys",
                                "duck",
                                "fadeIn",
                                "fadeOut",
                                "fadeInAt",
                                "fadeOutAt",
                            ],
                        );
                        v["rel"] = json!(row.item.n("start", 0) - start);
                        v["trackGain"] = json!(row.gain);
                        v
                    })
                    .collect::<Vec<_>>();
                let key = sha(serde_json::to_vec(&(
                    "audio-1",
                    parts,
                    end - start,
                    peak.to_bits(),
                ))?);
                Some((
                    self.cache.join(format!("{key}.pcm")),
                    self.cache.join(format!("{key}.audio.json")),
                ))
            } else {
                None
            };
            if let Some((pcm, side)) = cached.as_ref() {
                if let Ok(state) = read_json(side) {
                    if fs::symlink_metadata(pcm)
                        .is_ok_and(|m| m.is_file() && m.len() == ((end - start) * 384) as u64)
                        && hash_file(pcm)? == state.s("sha")
                    {
                        peak = f64::from_bits(state["peak"].as_u64().context("混音包络无效")?);
                        std::io::copy(&mut open_regular(pcm)?, &mut out)?;
                        reused += 1;
                        continue;
                    }
                }
            }
            let mixed = bytes(&self.mix_block(&rows, start, end, &mut peak)?);
            if let Some((pcm, side)) = cached {
                atomic(&pcm, &mixed)?;
                save(&side, &json!({"sha":sha(&mixed),"peak":peak.to_bits()}))?;
            }
            out.write_all(&mixed)?;
        }
        Ok((Some(path), reused))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ramp() {
        let mut v = studio::item(&uid(), 40, 1234, None);
        v["offset"] = json!(311);
        v["speed"] = json!(2);
        v["endSpeed"] = json!(0.125);
        for reverse in [false, true] {
            v["reverse"] = json!(reverse);
            for n in 0..2000 {
                let dt = n as f64 * 0.8;
                assert!(
                    (studio::source(&v, dt) - source(dt, 1234., 2., 0.125, 311., reverse)).abs()
                        < 1e-6
                )
            }
        }
    }
}
