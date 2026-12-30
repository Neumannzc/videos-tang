//! One-way editorial handoff. All cuts share absolute frame boundaries.
//! An unsupported time map becomes an explicit gap, never a shorter film.
use crate::{common::*, studio, task::Lane};
use std::collections::{BTreeMap, HashMap};
use url::Url;

#[derive(Clone, Copy)]
struct Grid(f64);
impl Grid {
    fn frame(self, ms: f64) -> i64 {
        (ms * self.0 / 1000.).round() as i64
    }
    fn time(self, n: i64) -> V {
        json!({"OTIO_SCHEMA":"RationalTime.1","rate":self.0,"value":n as f64})
    }
    fn range(self, start: i64, len: i64) -> V {
        json!({"OTIO_SCHEMA":"TimeRange.1","start_time":self.time(start),"duration":self.time(len)})
    }
    fn gap(self, len: i64) -> V {
        json!({"OTIO_SCHEMA":"Gap.1","name":"","metadata":{},"effects":[],"markers":[],"enabled":true,
            "source_range":self.range(0,len)})
    }
    fn marker(self, m: &V) -> V {
        json!({"OTIO_SCHEMA":"Marker.2","name":m["name"],"color":"GREEN","comment":m["name"],
         "marked_range":self.range(self.frame(m.f("at",0.)),1),"metadata":{"tang":{"ms":m["at"]}}})
    }
}

struct LaneData {
    name: String,
    kind: &'static str,
    position: i64,
    children: Vec<V>,
}
impl LaneData {
    fn start(name: &str, kind: &'static str) -> Self {
        Self {
            name: name.to_owned(),
            kind,
            position: 0,
            children: vec![],
        }
    }
    fn push(&mut self, g: Grid, from: i64, to: i64, clip: V) {
        if self.position < from {
            self.children.push(g.gap(from - self.position))
        }
        self.children.push(clip);
        self.position = to;
    }
    fn finish(mut self, g: Grid, duration: i64) -> V {
        if self.position < duration {
            self.children.push(g.gap(duration - self.position))
        }
        json!({"OTIO_SCHEMA":"Track.1","kind":self.kind,"name":self.name,"metadata":{},
            "source_range":null,"effects":[],"markers":[],"enabled":true,"children":self.children})
    }
}

fn clock(ms: i64) -> String {
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3600000,
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}
fn subtitles(cues: &mut [&V]) -> String {
    cues.sort_by_key(|c| c.n("start", 0));
    let mut out = String::new();
    for (n, c) in cues.iter().enumerate() {
        let clean = c
            .s("text")
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            n + 1,
            clock(c.n("start", 0)),
            clock(studio::at_end(c)),
            clean
        ));
    }
    out
}

fn changed(i: &V, defaults: &V, fields: &[&str]) -> bool {
    fields.iter().any(|&k| i.f(k, 0.) != defaults.f(k, 0.))
}
fn limitations(i: &V, t: &V, normal: &V) -> Vec<&'static str> {
    let mut list = vec![];
    if i["kind"] == "text" {
        if t.b("hidden") {
            list.push("隐藏的文字未导出")
        } else if !studio::subtitle(i) {
            list.push("标题或普通文字需在目标软件重建")
        }
        return list;
    }
    if i.b("reverse") {
        list.push("倒放")
    }
    if i.b("freeze") {
        list.push("定格")
    }
    if i.f("speed", 1.) != 1. || i.f("endSpeed", 1.) != 1. {
        list.push("变速")
    }
    if i["kind"] != "audio" {
        if t.b("hidden") {
            list.push("轨道画面已隐藏")
        }
        if i["kind"] == "image" {
            list.push("图片时长和缩放需核对")
        }
        if i["mask"]["type"] != "none" {
            list.push("蒙版")
        }
        if changed(
            &i["grade"],
            &normal["grade"],
            &[
                "light",
                "contrast",
                "saturation",
                "warmth",
                "hue",
                "shadows",
                "highlights",
                "blur",
            ],
        ) {
            list.push("调色或模糊")
        }
        if changed(
            &i["crop"],
            &normal["crop"],
            &["top", "bottom", "left", "right"],
        ) {
            list.push("裁剪")
        }
        if i.b("backdrop")
            || i.b("flipX")
            || i.b("flipY")
            || i["fit"] != "contain"
            || changed(i, normal, &["scale", "opacity", "x", "y", "angle"])
        {
            list.push("构图或透明度")
        }
        if i["intro"] != "cut" || i["outro"] != "cut" || t.get("transitionFor").is_some() {
            list.push("转场或叠化")
        }
    }
    if !i.arr("keys").is_empty() {
        list.push("关键帧")
    }
    if t.b("muted") || i.b("silent") || t.f("gain", 100.) == 0. {
        list.push("未输出静音片段的声音")
    } else if i.b("duck")
        || t.f("gain", 100.) != 100.
        || changed(i, normal, &["fadeIn", "fadeOut", "gain"])
    {
        list.push("音量、闪避或淡入淡出")
    }
    list
}
struct Handoff {
    timeline: V,
    manifest: V,
    captions: String,
    warnings: Vec<V>,
    summary: V,
}
impl Handoff {
    fn publish(&self, dir: &Path) -> Result<()> {
        mkdir(dir)?;
        save(&dir.join("timeline.otio"), &self.timeline)?;
        atomic(
            &dir.join("timeline.kdenlive"),
            &crate::kdenlive::write(&self.timeline, &self.manifest)?,
        )?;
        save(&dir.join("sources.json"), &self.manifest)?;
        if !self.captions.is_empty() {
            atomic(&dir.join("subtitles.srt"), self.captions.as_bytes())?
        }
        let s = &self.summary;
        let mut note = format!(
            "{} · v{}\n{} × {}　{} fps　{} 条轨道　{} 个标记　{} 句字幕\n\n",
            s.s("name"),
            s["revision"],
            s["width"],
            s["height"],
            s["fps"],
            s["tracks"],
            s["markers"],
            s["captions"]
        );
        note.push_str("Kdenlive 请直接打开 timeline.kdenlive。25.12.3 通过 OTIO 导入再保存可能丢失部分源入点。另存后请核对尾帧和渲染范围。\n其他支持 OpenTimelineIO 的编辑器可导入 timeline.otio，核对画布与帧率。\n原片使用本机绝对路径，未随目录复制。移动素材后请按 sources.json 中的路径、编号和 SHA-256 重连。\n普通切点按工程帧率取最近帧，原始毫秒范围保存在 sources.json。视频与其声音分轨。\n");
        if !self.captions.is_empty() {
            note.push_str("另行导入 subtitles.srt。仅包含可见字幕的文字与时间，不含样式。\n")
        }
        note.push_str("复杂处理请按下列记录复原，并以棠剪输出的成片为准。\n\n");
        for w in &self.warnings {
            note.push_str(&format!(
                "{}  {}  {}  {}\n",
                clock(w.n("at", 0)),
                w.s("track"),
                w.s("name"),
                w.s("reason")
            ));
        }
        atomic(&dir.join("交接说明.txt"), note.as_bytes())
    }
}

impl Engine {
    fn handoff(&self, f: &V) -> Result<Handoff> {
        let g = Grid(f.f("fps", 30.));
        let duration = g.frame(studio::duration(f) as f64);
        ensure!(duration > 0, "时间线不足一帧");
        let mut media = BTreeMap::<String, V>::new();
        let mut by_track = HashMap::<&str, Vec<&V>>::new();
        for i in f.arr("items") {
            by_track.entry(i.s("track")).or_default().push(i);
            if i["kind"] == "text" {
                continue;
            }
            let key = i.s("asset");
            if !media.contains_key(key) {
                let a = self.asset(key)?;
                let path = self.live(&a)?;
                let url = Url::from_file_path(&path).map_err(|_| anyhow!("无法引用本机文件"))?;
                let mut info = fields(
                    &a,
                    &[
                        "id", "sha", "audio", "title", "duration", "fps", "variable", "rotation",
                    ],
                );
                merge(
                    &mut info,
                    json!({"url":url.as_str(),"path":path,"file":a["file"]}),
                );
                media.insert(key.into(), info);
            }
            ensure!(i["sha"] == media[key]["sha"], "原片版本已变化，请重新定位");
        }
        let mut rows = vec![];
        let mut cues = vec![];
        let mut notes = vec![];
        let mut video = vec![];
        let mut audio = vec![];
        let default = studio::item("", 0, 1, None);
        let mut linked = 0;
        for t in f.arr("tracks") {
            let Some(mut group) = by_track.remove(t.s("id")) else {
                continue;
            };
            group.sort_by_key(|i| i.n("start", 0));
            let name = t.s("name");
            let mut visual = LaneData::start(name, "Video");
            let mut sound = LaneData::start(
                &if t["kind"] == "video" {
                    format!("{name} · 原声")
                } else {
                    name.into()
                },
                "Audio",
            );
            for i in group {
                let mut why = limitations(i, t, &default);
                let a = g.frame(i.f("start", 0.));
                let b = g.frame(studio::at_end(i) as f64);
                let mut row = fields(
                    i,
                    &[
                        "id", "name", "track", "kind", "asset", "start", "length", "offset",
                        "speed", "endSpeed", "freeze", "reverse",
                    ],
                );
                row["trackName"] = json!(name);
                if i["kind"] == "text" {
                    if studio::subtitle(i) && !t.b("hidden") && !i.s("text").trim().is_empty() {
                        cues.push(i)
                    }
                } else {
                    let src = &media[i.s("asset")];
                    let image = i["kind"] == "image";
                    let available = if image {
                        b - a
                    } else {
                        (src.f("duration", 0.) * g.0 / 1000.).ceil() as i64
                    };
                    let from = if image {
                        0
                    } else {
                        g.frame(i.f("offset", 0.)).min((available - (b - a)).max(0))
                    };
                    let mut picture = i["kind"] != "audio" && !t.b("hidden");
                    let mut audible = src.b("audio")
                        && !image
                        && !t.b("muted")
                        && !i.b("silent")
                        && t.f("gain", 100.) > 0.;
                    if src.b("variable") {
                        why.push("可变帧率需核对切点")
                    }
                    if src.n("rotation", 0) != 0 {
                        why.push("原片旋转方向需核对")
                    }
                    if a == b {
                        why.push("短于帧网格，已省略")
                    }
                    if b - a > available {
                        why.push("源片可用帧不足")
                    }
                    if a == b
                        || b - a > available
                        || i.b("freeze")
                        || i.b("reverse")
                        || i.f("speed", 1.) != 1.
                        || i.f("endSpeed", 1.) != 1.
                    {
                        picture = false;
                        audible = false;
                    }
                    if picture || audible {
                        // Kdenlive 25.12 interprets target_url as a filesystem path,
                        // including percent escapes. The manifest also retains a URI.
                        let clip = json!({"OTIO_SCHEMA":"Clip.2","name":i["name"],"effects":[],"markers":[],"enabled":true,
                            "metadata":{"tang":{"item":i["id"],"asset":i["asset"],"start_ms":i["start"],"offset_ms":i["offset"],"duration_ms":i["length"]}},
                            "source_range":g.range(from,b-a),"active_media_reference_key":"DEFAULT_MEDIA",
                            "media_references":{"DEFAULT_MEDIA":{"OTIO_SCHEMA":"ExternalReference.1","name":src["title"],
                               "available_range":g.range(0,available),"target_url":src["path"],"metadata":{"tang":{"sha256":src["sha"]}}}}});
                        if picture {
                            visual.push(g, a, b, clip.clone())
                        }
                        if audible {
                            sound.push(g, a, b, clip)
                        }
                        linked += 1;
                    } else if b > a {
                        why.push("时间线保留空位")
                    }
                    merge(
                        &mut row,
                        json!({"sourceEnd":i.f("offset",0.)+studio::span(i),
                        "startFrame":a,"frames":b-a,"inFrame":from,"picture":picture,"sound":audible}),
                    );
                }
                if !why.is_empty() {
                    row["limitations"] = json!(why);
                    notes.push(json!({"id":i["id"],"at":i["start"],"name":i.s("name").chars().take(80).collect::<String>(),
                        "track":name,"reason":why.join("、")}));
                }
                rows.push(row);
            }
            if !visual.children.is_empty() {
                video.push(visual.finish(g, duration))
            }
            if !sound.children.is_empty() {
                audio.push(sound.finish(g, duration))
            }
        }
        let markers = f
            .arr("markers")
            .iter()
            .map(|m| g.marker(m))
            .collect::<Vec<_>>();
        let mut meta = fields(f, &["id", "name", "revision", "width", "height", "fps"]);
        merge(
            &mut meta,
            json!({"frames":duration,"duration":studio::duration(f)}),
        );
        let captions = subtitles(&mut cues);
        let mut summary = meta.clone();
        merge(
            &mut summary,
            json!({"tracks":video.len()+audio.len(),"video":video.len(),"audio":audio.len(),
            "linked":linked,"media":media.len(),"captions":cues.len(),"markers":markers.len(),"warnings":notes.len()}),
        );
        video.extend(audio);
        let timeline = json!({"OTIO_SCHEMA":"Timeline.1","name":f["name"],"metadata":{"tang":meta},
            "global_start_time":g.time(0),"tracks":{"OTIO_SCHEMA":"Stack.1","name":"tracks","children":video,
               "metadata":{},"effects":[],"source_range":null,"enabled":true,"markers":markers}});
        let manifest = json!({"project":meta,"media":media,"tracks":f["tracks"],"items":rows,"markers":f["markers"]});
        Ok(Handoff {
            timeline,
            manifest,
            captions,
            warnings: notes,
            summary,
        })
    }

    pub fn exchange(&self, a: &V) -> Result<V> {
        ensure!(!self.jobs.maintenance(), "正在维护工作区");
        let op = a.field("op")?;
        ensure!(
            matches!(op, "inspect" | "export"),
            "请选择检查或导出交接文件"
        );
        let c = Cancel::new();
        let _slot = self.jobs.enter(Lane::Copy, &c)?;
        let f = self.film(a.s("id"))?;
        if op == "export" {
            ensure!(
                a["revision"] == f["revision"],
                "工程已更新，请重新检查交接内容"
            )
        }
        let bundle = self.handoff(&f)?;
        let mut response = bundle.summary.clone();
        response["issues"] = json!(&bundle.warnings[..bundle.warnings.len().min(120)]);
        if op == "inspect" {
            return Ok(response);
        }
        ensure!(
            response.n("linked", 0) > 0,
            "没有可交接的常速音视频片段，请先检查兼容性"
        );
        let mut input = fields(a, &["folder"]);
        self.pin_destination(&mut input)?;
        let local = input.s("folder").is_empty();
        let parent = if local {
            self.path("exports")?
        } else {
            self.checked_destination(&input)?
        };
        let stage = if local {
            Stage::tracked(&parent, &self.key)?
        } else {
            Stage::new(&parent)?
        };
        let sub = stage.0.join("handoff");
        bundle.publish(&sub)?;
        let target = allocate(
            &parent,
            &format!("{} · v{}", f.s("name"), f["revision"]),
            "otiofiles",
        )?;
        self.verify()?;
        ensure!(
            self.film(f.s("id"))?["revision"] == f["revision"],
            "工程已更新，请重新导出"
        );
        self.check_sources(&f, false, &c)?;
        if !local {
            self.checked_destination(&input)?;
        }
        publish_folder(&sub, &target)?;
        response["path"] = json!(target);
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn absolute_frames_avoid_drift() {
        let g = Grid(30000. / 1001.);
        let mut last = 0;
        let mut total = 0;
        for i in 1..=2000 {
            let frame = g.frame((i * 317) as f64);
            total += frame - last;
            last = frame;
        }
        assert_eq!(total, 19001);
    }
}
