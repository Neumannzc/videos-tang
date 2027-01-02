//! Compare the Worklet take against the same microphone track encoded by
//! MediaRecorder. A continuous Worklet clock does not guarantee that WebKit
//! delivered every input block on time. Never insert silence or stretch a take.
use crate::common::*;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};

const BIN_MS: i32 = 5;
const BIN_BYTES: usize = BIN_MS as usize * 48 * 2;
const WINDOW: usize = 500 / BIN_MS as usize;

fn envelope(reader: impl Read, bytes: u64) -> Result<Vec<f64>> {
    let mut reader = BufReader::new(reader);
    let mut block = [0; BIN_BYTES];
    let bins = bytes as usize / BIN_BYTES;
    let mut result = Vec::with_capacity(bins);
    for _ in 0..bins {
        reader.read_exact(&mut block)?;
        let sum: u32 = block
            .chunks_exact(2)
            .step_by(2)
            .map(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() as u32)
            .sum();
        result.push((sum as f64 / (BIN_BYTES / 4) as f64 / 256.).ln_1p());
    }
    // Smooth isolated 128-sample holes, keeping the same origin on both sides.
    for k in 0..bins.saturating_sub(2) {
        result[k] = (result[k] + 2. * result[k + 1] + result[k + 2]) * 0.25;
    }
    result.truncate(bins.saturating_sub(2));
    Ok(result)
}

fn locate(window: &[f64], guide: &[f64], low: i32, high: i32) -> Option<i32> {
    let n = window.len() as f64;
    let mean = window.iter().sum::<f64>() / n;
    let power = window.iter().map(|x| (x - mean).powi(2)).sum::<f64>();
    if power < 0.001 * n {
        return None;
    }
    let start = low.max(0) as usize;
    let end = guide.len().min(usize::try_from(high).ok()? + window.len());
    let score = |y: &[f64]| {
        let (mut sum, mut sum_sq, mut product) = (0., 0., 0.);
        for (&a, &b) in window.iter().zip(y) {
            sum += b;
            sum_sq += b * b;
            product += a * b;
        }
        let variance = sum_sq - sum * sum / n;
        if variance < 0.001 * n {
            return 0.;
        }
        (product - mean * sum) / (power * variance).sqrt()
    };
    let scores: Vec<_> = guide
        .get(start..end)?
        .windows(window.len())
        .map(score)
        .collect();
    let (at, &peak) = scores
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.total_cmp(b))?;
    // Silence and repetitive patterns can admit several equally good shifts.
    if peak < 0.85
        || scores
            .iter()
            .enumerate()
            .any(|(i, &v)| i.abs_diff(at) >= 6 && peak - v < 0.036)
    {
        return None;
    }
    Some((start + at) as i32)
}

#[derive(PartialEq, Debug)]
enum Match {
    Uncertain,
    Stable,
    Review(i32),
    Aligned { offset_ms: i32, drift_ms: i32 },
}

fn compare(raw: &[f64], guide: &[f64], lead_ms: i32, extra_bytes: i64) -> Match {
    // The recorder starts before the first picture. Follow the peak locally
    // across zero lag. Reacquire it after gaps so we can flag a suspect take.
    let mut points: Vec<(i32, i32)> = Vec::new();
    let lead = (lead_ms + BIN_MS / 2) / BIN_MS;
    let mut last = lead;
    for (i, window) in raw.chunks_exact(WINDOW).enumerate() {
        let start = (i * WINDOW) as i32;
        let (low, high) = match points.last() {
            None => ((lead - 60).max(0), lead + 12),
            Some((time, _)) if start * BIN_MS - time > 2000 => (last - 60, last + 60),
            _ => (last - 14, last + 14),
        };
        if let Some(at) = locate(window, guide, start + low, start + high) {
            last = at - start;
            points.push((start * BIN_MS, last * BIN_MS));
        }
    }
    if points.len() < 6 {
        return Match::Uncertain;
    }
    let median = |triple: &[(i32, i32)]| {
        let mut ms = [triple[0].1, triple[1].1, triple[2].1];
        ms.sort_unstable();
        ms[1]
    };
    let first = &points[..3];
    let last = &points[points.len() - 3..];
    let offset_ms = median(first);
    let drift_ms = offset_ms - median(last);
    // Require evidence at both ends and across the take. Never substitute
    // audio for an isolated clock jump, a reversed drift or a short tail.
    let duration_ms = raw.len() as i32 * BIN_MS;
    let reliable = ((lead_ms - 200).max(0)..=lead_ms + 30).contains(&offset_ms)
        && first[0].0 <= 2000
        && first[2].0 <= 4500
        && last[0].0 >= duration_ms - 5000
        && last[2].0 >= duration_ms - 2500
        && first.iter().all(|p| (p.1 - offset_ms).abs() <= 20)
        && points.len() as i32 * 3000 >= duration_ms
        && points
            .windows(2)
            .all(|w| w[1].0 - w[0].0 <= 6000 && (w[1].1 - w[0].1).abs() < 65)
        && extra_bytes >= i64::from(offset_ms) * 96
        && extra_bytes <= (i64::from(lead_ms) + 1000) * 96;
    if drift_ms.abs() <= 40 {
        return if reliable {
            Match::Stable
        } else {
            Match::Uncertain
        };
    }
    if reliable && drift_ms > 0 {
        Match::Aligned {
            offset_ms,
            drift_ms,
        }
    } else {
        Match::Review(drift_ms)
    }
}

fn open(path: &Path) -> Result<File> {
    let temp = crate::vault::data_dir()?.join("recordings");
    ensure!(
        path.parent() == Some(&temp)
            && path
                .file_name()
                .is_some_and(|k| valid_id(&k.to_string_lossy())),
        "录音文件无效"
    );
    open_regular(path)
}

fn synchronize(
    engine: &Engine,
    input: &V,
    mut raw: File,
    stage: &Stage,
    cancel: &Cancel,
) -> Result<Match> {
    let guide = Path::new(input.field("reference")?);
    let lead = input.n("leadMs", -1);
    ensure!(
        (0..=8000).contains(&lead)
            && (25..=32 * 1024 * 1024).contains(&open(guide)?.metadata()?.len()),
        "同步参考无效"
    );
    // Only process the exact 48 kHz mono, s16le WAV written by voice.tsx.
    let mut header = [0; 44];
    raw.read_exact(&mut header)?;
    let size = u32::from_le_bytes(header[40..44].try_into()?) as u64;
    ensure!(
        &header[..4] == b"RIFF"
            && &header[8..16] == b"WAVEfmt "
            && header[16..36]
                == [16, 0, 0, 0, 1, 0, 1, 0, 128, 187, 0, 0, 0, 119, 1, 0, 2, 0, 16, 0]
            && &header[36..40] == b"data"
            && (8 * 96000..=1020 * 96000).contains(&size)
            && size.is_multiple_of(2)
            && size + 44 == raw.metadata()?.len()
            && u32::from_le_bytes(header[4..8].try_into()?) as u64 == size + 36,
        "跟录格式无效"
    );
    // Retain decoded PCM only in a private, unlinked file. Bound actual bytes
    // as well as decode time. This avoids another full take in WebKit's heap.
    let path = stage.0.join("guide.pcm");
    let mut pcm = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)?;
    fs::remove_file(path)?;
    let mut length = 0u64;
    // WebM already frames the Opus packets. WebKit can use an absolute
    // time base, so bound the decoded sample count, not the output timestamp.
    crate::process::pipe(
        engine
            .ffmpeg(cancel)?
            .args([
                "-protocol_whitelist",
                "file",
                "-xerror",
                "-fflags",
                "+noparse+nofillin",
                "-f",
                "matroska",
                "-c:a",
                "opus",
                "-i",
            ])
            .arg(guide)
            .args([
                "-map", "0:a:0", "-vn", "-ar", "48000", "-ac", "1", "-f", "s16le", "pipe:1",
            ]),
        &[],
        cancel,
        60,
        1024,
        |bytes| {
            length += bytes.len() as u64;
            ensure!(length <= size + 10 * 96000, "参考录音超长");
            pcm.write_all(bytes)?;
            Ok(())
        },
    )?;
    pcm.rewind()?;
    let result = compare(
        &envelope(raw, size)?,
        &envelope(&pcm, length)?,
        lead as i32,
        length as i64 - size as i64,
    );
    if let Match::Aligned { offset_ms, .. } = result {
        pcm.seek(SeekFrom::Start(offset_ms as u64 * 96))?;
        let mut out = File::create_new(stage.0.join("aligned.wav"))?;
        out.write_all(&header)?;
        ensure!(
            std::io::copy(&mut pcm.take(size), &mut out)? == size,
            "录音末尾不完整"
        );
    }
    Ok(result)
}

impl Engine {
    pub(super) fn record(&self, input: &V) -> Result<V> {
        let file = Path::new(input.field("path")?);
        let raw = open(file)?;
        ensure!(
            (25..=100663296).contains(&raw.metadata()?.len()),
            "录音为空或超过 96 MiB"
        );
        let c = Cancel::new();
        let _permit = self.jobs.enter(crate::task::Lane::Copy, &c)?;
        let stage = Stage::tracked(&self.path(CLIP)?, &self.key)?;
        // A missing/failed optional recorder must never lose the primary take.
        let timing = if input.get("reference").is_some() {
            synchronize(self, input, raw, &stage, &c).unwrap_or(Match::Uncertain)
        } else {
            Match::Uncertain
        };
        let out = if matches!(timing, Match::Aligned { .. }) {
            stage.0.join("aligned.wav")
        } else {
            let out = stage.0.join("record.wav");
            crate::process::capture(
                self.ffmpeg(&c)?
                    .args(["-protocol_whitelist", "file", "-i"])
                    .arg(file)
                    .args([
                        "-map",
                        "0:a:0",
                        "-vn",
                        "-t",
                        "3600",
                        "-ar",
                        "48000",
                        "-ac",
                        "1",
                        "-c:a",
                        "pcm_s16le",
                    ])
                    .arg(&out),
                &[],
                &c,
                180,
                8192,
            )?;
            out
        };
        let v = self.publish_media(
            &out,
            &json!({"title":format!("旁白 {}",now()),"topic":"录音","kind":"clip"}),
            "",
            false,
            &c,
        )?;
        let mut asset = self.asset(v.s("asset"))?;
        if input.get("reference").is_some() {
            asset["voiceSync"] = match timing {
                Match::Uncertain => json!({"status":"unchecked"}),
                Match::Stable => json!({"status":"stable"}),
                Match::Review(ms) => json!({"status":"review","driftMs":ms}),
                Match::Aligned {
                    offset_ms,
                    drift_ms,
                } => json!({"status":"aligned","driftMs":drift_ms,"offsetMs":offset_ms}),
            };
        }
        Ok(asset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each window has varying energy. The guide starts 100 ms before the
    // take. A growing lag simulates silent input blocks on a continuous clock.
    fn samples(drift: i32) -> (Vec<f64>, Vec<f64>) {
        let n = 48 * WINDOW;
        let guide: Vec<_> = (0..n + 40)
            .map(|i| {
                let t = i as f64;
                (t * 0.47 + t * t * 0.002).sin().abs() + (t * 0.137).cos().abs()
            })
            .collect();
        let take = (0..n)
            .map(|i| {
                let shift = i as i32 * drift / n as i32;
                guide[(i as i32 + 20 - shift) as usize]
            })
            .collect();
        (take, guide)
    }

    #[test]
    fn only_correct_clear_drift_with_complete_coverage() {
        for drift in [0, 2, 5, 8] {
            let (take, guide) = samples(drift);
            assert_eq!(compare(&take, &guide, 165, 19200), Match::Stable);
        }
        let (take, guide) = samples(32);
        assert!(matches!(
            compare(&take, &guide, 165, 19200),
            Match::Aligned {
                offset_ms: 95..=105,
                drift_ms: 145..=165
            }
        ));
        assert!(matches!(
            compare(&take, &guide, 165, 9000),
            Match::Review(_)
        ));
        assert!(matches!(
            compare(&take, &guide, 165, 200000),
            Match::Review(_)
        ));
        let (take, guide) = samples(-14);
        assert!(matches!(
            compare(&take, &guide, 165, 19200),
            Match::Review(_)
        ));
    }

    #[test]
    fn avoid_silence_periodic_input_and_unsupported_gaps() {
        let (mut take, guide) = samples(32);
        let silent = vec![0.; take.len()];
        assert_eq!(compare(&silent, &guide, 165, 19200), Match::Uncertain);
        let repeat: Vec<_> = (0..take.len()).map(|i| (i % 8) as f64).collect();
        assert_eq!(compare(&repeat, &repeat, 165, 19200), Match::Uncertain);
        take[6 * WINDOW..27 * WINDOW].fill(0.);
        assert!(matches!(
            compare(&take, &guide, 165, 19200),
            Match::Review(_)
        ));
    }
}
