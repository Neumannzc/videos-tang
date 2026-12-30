//! Managed preview files share the segment budget, but are never delivery
//! inputs. A window can cancel its own work without interrupting the scrubber.
use crate::{common::*, composite, studio, task::Lane};
use std::{collections::HashMap, fs};

const BLOCK: i64 = 5000;
const ZONE: i64 = 120000;
struct Timeline<'a> {
    film: &'a V,
    rows: Vec<(&'a V, Vec<&'a V>)>,
}
impl<'a> Timeline<'a> {
    fn new(f: &'a V) -> Self {
        let mut items = HashMap::<&str, Vec<&V>>::new();
        for i in f.arr("items") {
            items.entry(i.s("track")).or_default().push(i);
        }
        let mut rows = vec![];
        for t in f.arr("tracks") {
            if let Some(mut row) = items.remove(t.s("id")) {
                row.sort_by_key(|i| i.n("start", 0));
                rows.push((t, row));
            }
        }
        Self { film: f, rows }
    }
    fn signature(
        &self,
        from: i64,
        to: i64,
        res: i64,
        mut check: impl FnMut(&V) -> Result<()>,
    ) -> Result<String> {
        let mut clips = vec![];
        for (t, row) in &self.rows {
            let mut parts = vec![];
            let begin = row.partition_point(|i| studio::at_end(i) <= from);
            for (pos, &i) in row.iter().enumerate().skip(begin) {
                if i.n("start", 0) >= to {
                    break;
                }
                if let Some(prev) =
                    composite::transition(row, pos, from.max(i.n("start", 0)) as f64)
                {
                    check(prev)?;
                    parts.push(prev);
                }
                check(i)?;
                parts.push(i);
            }
            if !parts.is_empty() {
                clips.push((fields(t, &["id", "kind", "hidden", "muted", "gain"]), parts))
            }
        }
        // Project name, markers, selection and version metadata do not render.
        let board = fields(self.film, &["id", "width", "height", "fps", "background"]);
        Ok(sha(serde_json::to_vec(&(
            "preview-1",
            VERSION,
            board,
            from,
            to,
            res,
            clips,
        ))?))
    }
}
impl Engine {
    fn preview_paths(&self, k: &str) -> Result<(PathBuf, PathBuf)> {
        let k = id(k)?;
        Ok((
            inside(&self.cache, format!("segments/{k}.preview.mp4"))?,
            inside(&self.cache, format!("segments/{k}.preview.json"))?,
        ))
    }
    fn preview_receipt(&self, k: &str, c: &Cancel) -> Result<V> {
        let (path, meta) = self.preview_paths(k)?;
        let v = read_json(&meta)?;
        let stat = open_regular(&path)?.metadata()?;
        ensure!(
            v.s("key").starts_with(k)
                && stat.len() == v.n("size", 0) as u64
                && copy_hash(&path, None, c)? == v["hash"],
            "预览缓存已损坏，请重新准备"
        );
        Ok(v)
    }
    pub(crate) fn verify_preview(&self, k: &str) -> Result<()> {
        self.preview_receipt(k, &Cancel::new()).map(|_| ())
    }
    pub(crate) fn preview_cache(&self, a: &V, c: &Cancel) -> Result<V> {
        let op = a.field("op")?;
        ensure!(matches!(op, "status" | "render"), "预览操作无效");
        let build = op == "render";
        let f = &a["film"];
        studio::validate(f)?;
        let length = studio::duration(f);
        let start = a.range("start", 0, 0, length - 1)?;
        let end = a.range(
            "end",
            length,
            start + 1,
            length.min(start + if build { BLOCK } else { ZONE }),
        )?;
        let res = a.range("resolution", 960, 64, 1600)?;
        let _permit = self.jobs.enter(
            if build {
                Lane::Monitor
            } else {
                Lane::Thumbnail
            },
            c,
        )?;
        let mut assets = HashMap::<String, V>::new();
        let mut check = |i: &V| -> Result<()> {
            if i["kind"] == "text" {
                return Ok(());
            }
            let key = i.s("asset");
            if !assets.contains_key(key) {
                let v = self.asset(key)?;
                self.live(&v)?;
                assets.insert(key.to_owned(), v);
            }
            studio::validate_source(i, &assets[key])
        };
        let timeline = Timeline::new(f);
        let mut response = vec![];
        let mut from = start;
        while from < end {
            c.check()?;
            let to = (from + BLOCK).min(end);
            let key = timeline.signature(from, to, res, &mut check)?;
            let k = &key[..32];
            ensure!(!build || a["key"] == key, "预览区间已改变，请重新检查");
            let hit = self.preview_receipt(k, c).is_ok_and(|v| v["key"] == key);
            c.check()?;
            let mut part = json!({"start":from,"end":to,"id":k,"key":key,"ready":hit,"hit":hit});
            if build && !hit {
                let scale = (res as f64 / f.f("width", 0.).max(f.f("height", 0.))).min(1.);
                let edge = |n: &str| ((f.f(n, 0.) * scale / 2.).round() as i64 * 2).max(64);
                let settings = studio::settings(
                    f,
                    &json!({"start":from,"end":to,"width":edge("width"),"height":edge("height")}),
                )?;
                let stage = Stage::tracked(&self.cache, &self.key)?;
                let output = self.render(f, &settings, &stage.0, true, c)?;
                self.decode_check(&output.file, c)?;
                let receipt = json!({"key":key,"size":open_regular(&output.file)?.metadata()?.len(),
                    "hash":copy_hash(&output.file,None,c)?});
                c.check()?;
                self.verify()?;
                let (file, meta) = self.preview_paths(k)?;
                // The monitor lane serializes writes. A missing receipt never
                // makes a partial file eligible, including after interruption.
                fs::rename(&output.file, &file)?;
                save(&meta, &receipt)?;
                self.prune_segments(2 * 1024u64.pow(3))?;
                part["ready"] = json!(true);
                part["ms"] = output.stats["ms"].clone();
            }
            response.push(part);
            from = to;
        }
        Ok(if build {
            response.remove(0)
        } else {
            V::Array(response)
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundary_transition_uses_the_prior_clip() -> Result<()> {
        let mut f = studio::project("测试", 640, 360, 25.);
        let t = f["tracks"][0].s("id");
        let mut first = studio::item(t, 0, 5000, None);
        first["kind"] = json!("video");
        let mut second = studio::item(t, 5000, 5000, None);
        second["kind"] = json!("video");
        f["items"] = json!([first, second]);
        let key = |f: &V| Timeline::new(f).signature(5000, 10000, 480, |_| Ok(()));
        let old = key(&f)?;
        f["items"][0]["angle"] = json!(21);
        assert_eq!(old, key(&f)?);
        f["items"][1]["intro"] = json!("wipe");
        let overlap = key(&f)?;
        f["items"][0]["angle"] = json!(65);
        assert_ne!(overlap, key(&f)?);
        Ok(())
    }
}
