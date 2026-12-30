//! Kdenlive 25.12 can lose source in-points on save after an OTIO import.
//! Write its MLT project alongside the standard OTIO from the same frame cuts.
//! MLT "out" is inclusive. OTIO and the editor use an exclusive end.
use crate::common::*;
use std::{
    collections::BTreeMap,
    fmt::{Display, Write},
};
use uuid::Uuid;

fn prop(xml: &mut String, key: &str, value: impl Display) {
    let _ = write!(xml, "<property name=\"{key}\">");
    for c in value.to_string().chars() {
        match c {
            '<' => xml.push_str("&lt;"),
            '>' => xml.push_str("&gt;"),
            '&' => xml.push_str("&amp;"),
            '\t' | '\n' | '\r' => xml.push(c),
            '\u{fffe}' | '\u{ffff}' => xml.push(' '),
            _ if !c.is_control() => xml.push(c),
            _ => xml.push(' '),
        }
    }
    xml.push_str("</property>\n");
}
fn rate(fps: f64) -> (i64, i64) {
    for n in [24000, 30000, 48000, 60000, 120000] {
        if (fps - n as f64 / 1001.).abs() < 0.0001 {
            return (n, 1001);
        }
    }
    let frame = (fps * 100000.).round() as i64;
    let (mut a, mut b) = (frame, 100000);
    while b != 0 {
        (a, b) = (b, a % b)
    }
    (frame / a, 100000 / a)
}
fn reference(clip: &V) -> &V {
    &clip["media_references"]["DEFAULT_MEDIA"]
}
fn track(xml: &mut String, row: &V, n: usize, assets: &BTreeMap<&str, (usize, i64)>) -> Result<()> {
    let audio = row["kind"] == "Audio";
    let hide = if audio { "video" } else { "audio" };
    let mut length = 0;
    let mut pending = 0;
    writeln!(xml, "<playlist id=\"list{n}\">")?;
    for clip in row.arr("children") {
        let range = &clip["source_range"];
        let count = range["duration"].f("value", 0.) as i64;
        if clip["OTIO_SCHEMA"] == "Gap.1" {
            pending += count;
            continue;
        }
        if pending > 0 {
            writeln!(xml, "<blank length=\"{pending}\"/>")?;
            length += pending;
            pending = 0;
        }
        let start = range["start_time"].f("value", 0.) as i64;
        let id = assets[clip["metadata"]["tang"].s("asset")].0;
        writeln!(
            xml,
            "<entry producer=\"media{id}\" in=\"{start}\" out=\"{}\">",
            start + count - 1
        )?;
        prop(xml, "kdenlive:id", id);
        xml.push_str("</entry>\n");
        length += count;
    }
    writeln!(
        xml,
        "</playlist>\n<playlist id=\"mix{n}\"/>\n<tractor id=\"lane{n}\" in=\"0\" out=\"{}\">",
        length - 1
    )?;
    prop(xml, "kdenlive:track_name", row.s("name"));
    prop(xml, "kdenlive:timeline_active", 1);
    if audio {
        prop(xml, "kdenlive:audio_track", 1)
    }
    writeln!(xml,"<track hide=\"{hide}\" producer=\"list{n}\"/><track hide=\"{hide}\" producer=\"mix{n}\"/></tractor>")?;
    Ok(())
}
pub(crate) fn write(timeline: &V, manifest: &V) -> Result<Vec<u8>> {
    let project = &manifest["project"];
    let (rate_num, rate_den) = rate(project.f("fps", 30.));
    let (w, h) = (project.n("width", 0), project.n("height", 0));
    let length = project.n("frames", 0);
    let last = length - 1;
    let stack = &timeline["tracks"];
    let rows = stack.arr("children");
    let tracks = rows
        .iter()
        .rev()
        .filter(|r| r["kind"] == "Audio")
        .chain(rows.iter().filter(|r| r["kind"] == "Video"))
        .collect::<Vec<_>>();
    let mut assets = BTreeMap::new();
    for c in rows
        .iter()
        .flat_map(|t| t.arr("children"))
        .filter(|v| v["OTIO_SCHEMA"] == "Clip.2")
    {
        let id = c["metadata"]["tang"].s("asset");
        let n = assets.len() + 4;
        let count = reference(c)["available_range"]["duration"].f("value", 0.) as i64;
        let entry = assets.entry(id).or_insert((n, count));
        entry.1 = entry.1.max(count);
    }
    let mut xml=String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<mlt LC_NUMERIC=\"C\" producer=\"main_bin\" version=\"7.36.1\">\n");
    writeln!(xml,"<profile description=\"{w}x{h} {rate_num}/{rate_den} fps\" width=\"{w}\" height=\"{h}\" frame_rate_num=\"{rate_num}\" frame_rate_den=\"{rate_den}\" display_aspect_num=\"{w}\" display_aspect_den=\"{h}\" sample_aspect_num=\"1\" sample_aspect_den=\"1\" progressive=\"1\" colorspace=\"709\"/>")?;
    writeln!(xml, "<producer id=\"base\" in=\"0\" out=\"{last}\">")?;
    prop(&mut xml, "length", 2147483647);
    prop(&mut xml, "resource", "black");
    prop(&mut xml, "mlt_service", "color");
    prop(&mut xml, "kdenlive:playlistid", "black_track");
    xml.push_str("</producer>\n");
    for (key, &(n, count)) in &assets {
        let src = &manifest["media"][key];
        let image = picture(Path::new(src.s("path")));
        let tag = if image { "producer" } else { "chain" };
        writeln!(
            xml,
            "<{tag} id=\"media{n}\" in=\"0\" out=\"{}\">",
            count - 1
        )?;
        prop(&mut xml, "length", count);
        prop(&mut xml, "resource", src.s("path"));
        prop(
            &mut xml,
            "mlt_service",
            if image { "qimage" } else { "avformat" },
        );
        prop(&mut xml, "kdenlive:folderid", -1);
        prop(&mut xml, "kdenlive:id", n);
        prop(&mut xml, "kdenlive:control_uuid", Uuid::new_v4().braced());
        writeln!(xml, "</{tag}>")?;
    }
    for (n, t) in tracks.iter().enumerate() {
        track(&mut xml, t, n + 1, &assets)?
    }
    let seq = Uuid::new_v4().braced().to_string();
    writeln!(xml, "<tractor id=\"{seq}\" in=\"0\" out=\"{last}\">")?;
    for key in ["uuid", "control_uuid", "sequenceproperties.documentuuid"] {
        prop(&mut xml, &format!("kdenlive:{key}"), &seq);
    }
    let markers = stack
        .arr("markers")
        .iter()
        .map(|m| {
            json!({"type":3,"comment":m["name"],
        "pos":m["marked_range"]["start_time"].f("value",0.) as i64,"duration":0})
        })
        .collect::<Vec<_>>();
    let marks = serde_json::to_string(&markers)?;
    prop(&mut xml, "kdenlive:clipname", project.s("name"));
    let ms = (length * 1000 * rate_den + rate_num / 2) / rate_num;
    prop(
        &mut xml,
        "kdenlive:duration",
        format!(
            "{:02}:{:02}:{:02}.{:03}",
            ms / 3600000,
            ms / 60000 % 60,
            ms / 1000 % 60,
            ms % 1000
        ),
    );
    prop(&mut xml, "kdenlive:maxduration", length);
    prop(&mut xml, "kdenlive:producer_type", 17);
    prop(&mut xml, "kdenlive:id", 3);
    prop(&mut xml, "kdenlive:folderid", 2);
    prop(&mut xml, "kdenlive:markers", &marks);
    prop(&mut xml, "kdenlive:sequenceproperties.tracks", tracks.len());
    prop(&mut xml, "kdenlive:sequenceproperties.guides", &marks);
    xml.push_str("<track producer=\"base\"/>\n");
    for n in 1..=tracks.len() {
        writeln!(xml, "<track producer=\"lane{n}\"/>")?
    }
    for (index, t) in tracks.iter().enumerate() {
        let audio = t["kind"] == "Audio";
        xml.push_str("<transition>\n");
        prop(&mut xml, "a_track", 0);
        prop(&mut xml, "b_track", index + 1);
        prop(
            &mut xml,
            "mlt_service",
            if audio { "mix" } else { "qtblend" },
        );
        prop(&mut xml, "internal_added", 237);
        prop(&mut xml, "always_active", 1);
        if audio {
            prop(&mut xml, "sum", 1)
        }
        xml.push_str("</transition>\n");
    }
    xml.push_str("</tractor>\n<playlist id=\"main_bin\">\n");
    prop(&mut xml, "kdenlive:folder.-1.2", "Sequences");
    prop(&mut xml, "kdenlive:sequenceFolder", 2);
    prop(&mut xml, "kdenlive:docproperties.audioChannels", 2);
    prop(&mut xml, "kdenlive:docproperties.documentid", now());
    prop(&mut xml, "kdenlive:docproperties.version", "1.1");
    for key in ["uuid", "opensequences", "activetimeline"] {
        prop(&mut xml, &format!("kdenlive:docproperties.{key}"), &seq)
    }
    prop(&mut xml, "xml_retain", 1);
    writeln!(xml, "<entry producer=\"{seq}\" in=\"0\" out=\"0\"/>")?;
    for &(n, count) in assets.values() {
        writeln!(
            xml,
            "<entry producer=\"media{n}\" in=\"0\" out=\"{}\"/>",
            count - 1
        )?;
    }
    writeln!(
        xml,
        "</playlist>\n<tractor id=\"project\" in=\"0\" out=\"{last}\">"
    )?;
    prop(&mut xml, "kdenlive:projectTractor", 1);
    writeln!(
        xml,
        "<track producer=\"{seq}\" in=\"0\" out=\"{last}\"/></tractor>\n</mlt>"
    )?;
    Ok(xml.into_bytes())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_rates() {
        assert_eq!(rate(25.), (25, 1));
        assert_eq!(rate(30000. / 1001.), (30000, 1001));
        assert_eq!(rate(23.5), (47, 2));
    }
}
