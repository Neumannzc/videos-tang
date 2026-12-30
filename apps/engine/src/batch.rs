use crate::{catalog::component, common::*, media::secs, process::capture, studio};
use std::collections::HashSet;

fn dimensions(a: &V, s: &V) -> (i64, i64) {
    let crop = &s["crop"];
    let ow = if a.n("width", 0) > 0 {
        a.f("width", 0.)
    } else {
        1280.
    } * (1. - (crop.f("left", 0.) + crop.f("right", 0.)) / 100.);
    let oh = if a.n("height", 0) > 0 {
        a.f("height", 0.)
    } else {
        720.
    } * (1. - (crop.f("top", 0.) + crop.f("bottom", 0.)) / 100.);
    let w = s.n("width", 0);
    let h = s.n("height", 0);
    let even = |x: f64| ((x / 2.).round() as i64 * 2).clamp(64, 7680);
    (
        if w > 0 {
            w
        } else {
            even(if h > 0 { h as f64 * ow / oh } else { ow })
        },
        if h > 0 {
            h
        } else {
            even(if w > 0 { w as f64 * oh / ow } else { oh })
        },
    )
}
impl Engine {
    pub fn batch(self: &Arc<Self>, spec: &V, meta: &V) -> Result<V> {
        let mut s = json!({"category":"批量处理","pattern":"{名称} · {序号}","start":0,"duration":0,"width":0,"height":0,"fps":0,"fit":"contain","device":"auto","codec":"h264","bitrate":0,
   "crop":{"left":0,"right":0,"top":0,"bottom":0},"threshold":30,"maxShots":20,"skipPoor":true,"voice":false,"vision":false,"force":false});
        merge(&mut s, spec.clone());
        let action = s.field("action")?;
        ensure!(
            matches!(
                action,
                "video" | "audio" | "shots" | "cover" | "organize" | "analyze"
            ),
            "未知批处理类型"
        );
        ensure!(
            (1..=500).contains(&s.arr("ids").len()) && s.arr("selection").len() <= 500,
            "请一次选择 1 到 500 项素材"
        );
        component(s.s("category"), 48)?;
        let pattern = text(s.s("pattern"), 136)?;
        for flag in ["voice", "vision", "force"] {
            ensure!(s[flag].is_boolean(), "分析参数无效");
        }
        let max = s.range("maxShots", 20, 1, 500)? as usize;
        studio::range(&s, "threshold", 3., 95.)?;
        studio::range(&s, "fps", 0., 120.)?;
        studio::range(&s, "bitrate", 0., 250.)?;
        for k in ["width", "height"] {
            let n = s.range(k, 0, 0, 7680)?;
            ensure!(n == 0 || n >= 64 && n % 2 == 0, "宽高请使用偶数或填 0");
        }
        for k in ["start", "duration"] {
            s.range(k, 0, 0, 86400000)?;
        }
        studio::crop(&s["crop"])?;
        ensure!(
            matches!(s.s("device"), "cpu" | "auto" | "nvenc")
                && matches!(s.s("fit"), "contain" | "cover" | "stretch")
                && matches!(s.s("codec"), "aac" | "mp3" | "wav" | "hevc" | "h264"),
            "输出设置无效"
        );
        for p in s.arr("selection") {
            ensure!(s.arr("ids").contains(&p["id"]), "选段的来源无效");
            p.range("end", 0, p.range("start", -1, 0, 86400000)? + 1, 86400000)?;
        }
        let mut seen = HashSet::new();
        let mut inputs = vec![];
        for (n, k) in s.arr("ids").iter().enumerate() {
            let key = id(k.as_str().unwrap_or_default())?;
            if !seen.insert(key) {
                continue;
            }
            let a = self.asset(key)?;
            self.live(&a)?;
            let mut opts = s.clone();
            let o = opts.as_object_mut().unwrap();
            o.remove("ids");
            o.remove("selection");
            opts["sha"] = a["sha"].clone();
            opts["asset"] = json!(key);
            let data = if action == "shots" || action == "organize" && s["category"] == "自动分类"
            {
                self.insight(key).unwrap_or_default()
            } else {
                V::Null
            };
            if action == "organize" && s["category"] == "自动分类" {
                ensure!(
                    !matches!(data.s("category"), "" | "未分类"),
                    "请先生成画面标签"
                );
                opts["category"] = data["category"].clone();
            }
            let title = |shot: usize| {
                let mut name = pattern
                    .replace("{名称}", a.s("title"))
                    .replace("{序号}", &format!("{:03}", n + 1))
                    .replace("{分类}", opts.s("category"))
                    .replace("{镜头}", &format!("{:03}", shot.max(1)))
                    .replace("{编号}", &key[..6]);
                if shot > 0 && !pattern.contains("{镜头}") {
                    name += &format!(" · 镜头 {shot:03}")
                }
                filename(&name)
            };
            if action == "shots" {
                let mut shots = s
                    .arr("selection")
                    .iter()
                    .filter(|v| v["id"] == key)
                    .collect::<Vec<_>>();
                if shots.is_empty() {
                    shots = data
                        .arr("shots")
                        .iter()
                        .filter(|p| !s.b("skipPoor") || !p.b("dark") && !p.b("blur"))
                        .collect();
                }
                ensure!(
                    !shots.is_empty() && a.n("width", 0) > 0,
                    "请先分析镜头或选取有效范围"
                );
                for (idx, row) in shots.iter().take(max).enumerate() {
                    let (start, end) = crate::media::selection(row, a.n("duration", 0))?;
                    let mut v = opts.clone();
                    v["start"] = json!(start);
                    v["duration"] = json!(end - start);
                    inputs.push((title(idx + 1), v));
                }
            } else {
                inputs.push((
                    if action == "analyze" {
                        a.s("title").to_string()
                    } else {
                        title(0)
                    },
                    opts,
                ));
            }
        }
        Ok(json!(self.enqueue(
            if action == "analyze" {
                "analysis"
            } else {
                "batch"
            },
            inputs,
            meta
        )?))
    }
    pub fn batch_task(&self, job: &V, s: &V, c: &Cancel) -> Result<V> {
        let mut a = self.asset(s.s("asset"))?;
        ensure!(a["sha"] == s["sha"], "素材已变化");
        let file = self.verified(&a, c)?;
        let action = s.s("action");
        let title = component(job.s("name"), 100)?;
        let category = component(s.s("category"), 48)?;
        if action == "organize" {
            let _guard = lock(&self.write);
            a["title"] = json!(title);
            a["topic"] = json!(category);
            let dest = self.target(&a, &ext(&file), false)?;
            a["file"] = json!(dest.strip_prefix(&self.root)?);
            c.check()?;
            self.move_media(&file, &a, "")?;
            return Ok(json!({"path":dest,"asset":a["id"],"message":format!("整理至 {category}")}));
        }
        let tmp = Stage::tracked(&self.path(CLIP)?, &self.key)?;
        let (w, h) = dimensions(&a, s);
        let start = s.n("start", 0);
        let total = a.n("duration", 0);
        ensure!(start < total, "起点超过素材时长");
        let length = if s.n("duration", 0) > 0 {
            s.n("duration", 0)
        } else {
            total - start
        };
        let candidate = tmp.0.join("packets.mp4");
        let mut quick = V::Null;
        if matches!(action, "video" | "shots") && s.b("quickCut") {
            let mut input = s.clone();
            input["end"] = json!(start + length);
            ensure!(length > 0 && start + length <= total, "截取范围超过原片");
            quick = self.try_copy(&a, &input, &candidate, c)?;
        }
        let dest = if quick.b("copied") {
            candidate
        } else if action == "cover" {
            ensure!(a.n("width", 0) > 0, "请选择有效封面位置");
            let path = tmp.0.join("cover.jpg");
            let mut cmd = self.ffmpeg(c)?;
            if !picture(&file) {
                cmd.args([
                    "-ss",
                    &secs(start.min((total - (1000. / a.f("fps", 24.).max(1.)) as i64).max(0))),
                ]);
            }
            let vf = crate::render::fit_filter(&s["crop"], s.s("fit"), w, h);
            capture(
                cmd.args(["-protocol_whitelist", "file", "-i"])
                    .arg(&file)
                    .args([
                        "-map",
                        "0:V:0",
                        "-an",
                        "-frames:v",
                        "1",
                        "-vf",
                        &vf,
                        "-q:v",
                        "2",
                        "-threads",
                        "1",
                    ])
                    .arg(&path),
                &[],
                c,
                120,
                8192,
            )?;
            path
        } else {
            let audio = action == "audio";
            ensure!(
                if audio {
                    a.b("audio")
                } else {
                    a.n("width", 0) > 0
                },
                "媒体流不符合要求"
            );
            ensure!(length > 0 && start + length <= total, "截取范围超过原片");
            let fps = if s.f("fps", 0.) > 0. {
                s.f("fps", 0.)
            } else if a.f("fps", 0.) > 0. {
                a.f("fps", 0.).clamp(1., 120.)
            } else {
                30.
            };
            let mut f = studio::project(title, w, h, fps);
            let mut i = studio::item(
                f["tracks"][if audio { 3 } else { 0 }].s("id"),
                0,
                length,
                Some(&a),
            );
            merge(
                &mut i,
                json!({"silent":s.b("mute")&&!audio,"crop":s["crop"],"fit":s["fit"],"offset":start}),
            );
            if audio {
                i["kind"] = json!("audio");
            }
            f["items"] = json!([i]);
            let codec = if audio {
                match s.s("codec") {
                    "wav" => "wav",
                    "aac" => "aac",
                    _ => "mp3",
                }
            } else if s["codec"] == "hevc" {
                "hevc"
            } else {
                "h264"
            };
            let settings = studio::settings(
                &f,
                &json!({"device":s["device"],"bitrate":s["bitrate"],"codec":codec}),
            )?;
            self.render(&f, &settings, &tmp.0, false, c)?.file
        };
        self.verified(&a, c)?;
        let mut meta = fields(&a, &["site", "author", "url"]);
        merge(
            &mut meta,
            json!({"title":title,"kind":"clip","topic":category,"allocate":true,"note":format!("来自「{}」 · {start} ms · {length} ms",a.s("title"))}),
        );
        // Only the unmodified original can be reopened with the quick editor.
        // Re-encoded batch outputs may have crop/scale/mute settings.
        if quick.b("copied") && a["kind"] == "raw" {
            meta["clip"] = json!({"source":a["id"],"start":start,"end":start+length,"sourceHash":a["sha"],"mode":"original","boxes":[],"quickCut":quick});
        }
        let mut result = self.publish_media(&dest, &meta, job.s("project"), false, c)?;
        crate::quickcut::attach(&mut result, quick);
        Ok(result)
    }
}
