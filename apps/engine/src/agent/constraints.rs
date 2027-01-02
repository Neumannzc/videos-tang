//! Preserve explicit output requirements before showing the production card.
//! Only literal, bounded forms in this user turn are considered. This code
//! never grants a download, identifies a source by ID or approves delivery.
use super::intent::{has, local, number, prior};
use crate::common::*;
use regex::Regex;
use std::sync::LazyLock;
use unicode_normalization::UnicodeNormalization;

static OUTPUT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?:制作|生成|创建|合成|做|剪)(?:成)?(?:一[部个段条])?",
        r"(?:(?<time>[0-9]+(?:\.[0-9]+)?|[一二两三四五六七八九十]+)(?<unit>分钟|秒钟?)(?:的)?)?",
        r"(?<ratio>16:9|9:16|1:1|4:3|3:4)?(?<shape>竖屏|横屏|正方形|方形)?",
        r"(?:短片|影片|视频|成片|审片|片子)"
    ))
    .unwrap()
});
static COUNT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^(?:共|共计|一共|总共|合计|(?:只|仅)?(?:用|要)|从中选|(?:按画面|只|仅)?(?:选|选择|选取|挑选))?",
        r"([0-9]+|[一二两三四五六七八九十]+)个(?:分镜|镜头)$"
    ))
    .unwrap()
});
static RECENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:最近|最新)的?([0-9]+|[一二两三四五六七八九十]+)[条段个]本地(?:素材|视频|原片)")
        .unwrap()
});

fn time_value(value: &str, unit: &str) -> Result<f64> {
    let amount = value
        .parse::<f64>()
        .unwrap_or_else(|_| number(value) as f64);
    let seconds = if unit == "分钟" {
        amount * 60.
    } else {
        amount
    };
    ensure!((0.5..=3600.).contains(&seconds), "请检查成片总时长");
    Ok(seconds)
}

fn size(ratio: Option<&str>, shape: Option<&str>) -> Result<Option<String>> {
    let implied = match shape {
        Some("竖屏") => Some("9:16"),
        Some("横屏") => Some("16:9"),
        Some("方形" | "正方形") => Some("1:1"),
        _ => None,
    };
    if let (Some(r), Some(s)) = (ratio, implied) {
        ensure!(
            r == s || matches!((r, s), ("3:4", "9:16") | ("4:3", "16:9")),
            "成片画幅和方向不一致，请明确画幅"
        );
    }
    Ok(ratio.or(implied).map(str::to_owned))
}

fn unique<T: PartialEq>(current: &mut Option<T>, next: T) -> Result<()> {
    ensure!(
        current.as_ref().is_none_or(|x| x == &next),
        "制作要求中有多组不同的参数，请确认后再制作"
    );
    *current = Some(next);
    Ok(())
}

// Keep a marker for quoted titles and captions. Punctuation inside them
// must not start an instruction, nor should the words on either side join.
fn output_text(user: &str) -> String {
    let mut text = String::with_capacity(user.len());
    let mut end = None;
    let mut escaped = false;
    let mut nested = 0;
    let mut chars = user.nfkc().peekable();
    let mut in_word = false;
    while let Some(c) = chars.next() {
        let apostrophe = matches!(c, '\'' | '’')
            && in_word
            && chars.peek().is_some_and(char::is_ascii_alphanumeric);
        in_word = c.is_ascii_alphanumeric();
        if let Some((open, close)) = end {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == close && !apostrophe {
                if nested == 0 {
                    end = None;
                } else {
                    nested -= 1;
                }
            } else if c == open && open != close {
                nested += 1;
            }
            continue;
        }
        let close = match c {
            '「' => '」',
            '『' => '』',
            '“' => '”',
            '‘' => '’',
            '《' => '》',
            '〈' => '〉',
            '"' | '`' => c,
            '\'' if !apostrophe => c,
            _ => {
                text.push(c);
                continue;
            }
        };
        end = Some((c, close));
        text.push('"');
    }
    text
}

pub(super) fn apply(user: &str, a: &mut V, listed: bool) -> Result<Option<usize>> {
    let text = output_text(user);
    let mut seconds = None;
    let mut ratio = None;
    let mut count = None;
    let mut silent = None;
    let mut topics = None;
    let mut recent = None;
    for part in text.split([',', '。', ';', '!', '\n']) {
        let clause: String = part.split_whitespace().collect();
        // Only standalone, whole-film audio instructions. A title or a
        // request to mute one particular shot is not a global switch.
        match clause.as_str() {
            "保留原声" | "保留原音" | "保留原片声音" | "保留原始音频" | "不要静音" | "不静音" =>
            {
                unique(&mut silent, false)?;
            }
            "静音" | "全片静音" | "去掉原声" | "移除原声" | "不要原声" | "不保留原声" =>
            {
                unique(&mut silent, true)?;
            }
            _ => {}
        }
        // Avoid treating a quoted title, an input URL or a discarded option as output metadata.
        if clause.contains(['“', '”', '「', '」', '"', '不', '勿', '别']) || clause.contains("://")
        {
            continue;
        }
        if let Some(m) = RECENT.captures(&clause) {
            let limit = number(&m[1]);
            ensure!((1..=100).contains(&limit), "请检查最近本地素材条数");
            unique(&mut recent, limit)?;
        }
        for m in OUTPUT.captures_iter(&clause) {
            if let Some(t) = m.name("time") {
                unique(&mut seconds, time_value(t.as_str(), &m["unit"])?)?;
            }
            if let Some(r) = size(
                m.name("ratio").map(|v| v.as_str()),
                m.name("shape").map(|v| v.as_str()),
            )? {
                unique(&mut ratio, r)?;
            }
        }
        if let Some(m) = COUNT.captures(&clause) {
            let n = number(&m[1]);
            ensure!((1..=100).contains(&n), "请检查镜头总数");
            unique(&mut count, n)?;
        }
        // Preserve spaces in terms. Never infer a list of online search keywords.
        if let Some(raw) = ["依次是", "依次为", "分镜依次是", "分镜依次为", "分镜:"]
            .iter()
            .find_map(|p| part.trim().strip_prefix(p))
        {
            let words: Vec<&str> = raw.split('、').map(str::trim).collect();
            if words.len() >= 2
                && words
                    .iter()
                    .all(|x| !x.is_empty() && x.chars().count() <= 160)
            {
                unique(&mut topics, words)?;
            }
        }
    }
    let recent = recent.filter(|_| local(user));
    if let Some(n) = recent {
        ensure!(
            a.arr("localNumbers").len() <= n,
            "指定候选超过本次允许的本地素材条数"
        );
        // After a platform download a model can repeat the search ordinal
        // as a local list index even if no local list has ever been shown.
        // Only resolve the unambiguous, single most recent local item here.
        if n == 1
            && !listed
            && a.arr("localNumbers").len() == 1
            && !prior(user)
            && !has(
                &text,
                r"编号|序号|列表|[0-9一二两三四五六七八九十]\s*号|#\s*\d",
            )
        {
            a["localNumbers"] = json!([]);
        }
        a["localLimit"] = json!(n);
    }
    if let Some(v) = seconds {
        a["seconds"] = json!(v);
    }
    if let Some(v) = ratio {
        a["ratio"] = json!(v);
    }
    if let Some(v) = silent {
        a["silent"] = json!(v);
    }
    if let Some(n) = count {
        a["count"] = json!(n);
        if let Some(words) = topics.filter(|_| {
            a.n("maxDownloads", 0) == 0 && a.arr("links").is_empty() && a.arr("numbers").is_empty()
        }) {
            ensure!(
                words.len() == n && n <= 24,
                "分镜列表与镜头数不一致或超过 24 个分镜，请确认"
            );
            a["queries"] = json!(words);
        }
    }
    // A plain cut of the latest clip needs no semantic matching. A model's
    // unsolicited vision flag must not force installation of the CLIP kit.
    if recent == Some(1)
        && count == Some(1)
        && a.b("vision")
        && a.arr("queries").is_empty()
        && a.arr("numbers").is_empty()
        && a.arr("links").is_empty()
        && a.n("maxDownloads", 0) == 0
        && !has(&text, "画面|图文|视觉|语义|分析|识别|检索|clip|vision")
    {
        a["vision"] = json!(false);
    }
    Ok(recent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_output_fields_win_over_generated_defaults() {
        let mut a = json!({"seconds":30,"count":8,"ratio":"9:16","localLimit":10,"silent":false});
        apply("用最近六条本地素材剪一条 4.5 秒的 1：1 方形短片。按画面选三个镜头，依次是小猫、New York 街道、湖面。",&mut a,false).unwrap();
        assert_eq!(
            a,
            json!({"seconds":4.5,"count":3,"ratio":"1:1","localLimit":6,"silent":false,"queries":["小猫","New York 街道","湖面"]})
        );
        let mut a = json!({});
        apply("制作一条两分钟横屏短片，共 12 个镜头", &mut a, false).unwrap();
        assert_eq!(a, json!({"seconds":120.0,"count":12,"ratio":"16:9"}));
    }

    #[test]
    fn source_lengths_and_ordinals_do_not_override_output() {
        let mut a = json!({"seconds":45,"count":10});
        apply(
            "用 8 秒的竖屏视频制作短片，每条一个镜头，第3个镜头用公园。标题「做一条2秒视频」",
            &mut a,
            false,
        )
        .unwrap();
        assert_eq!(a, json!({"seconds":45,"count":10}));
        assert!(apply("做一条3秒1:1横屏短片", &mut a, false).is_err());
        assert!(apply("做一条短片，3个镜头，依次是街景、海边", &mut a, false).is_err());
    }

    #[test]
    fn recent_count_is_not_a_previous_list_selection() {
        let mut a = json!({"localNumbers":[2],"localLimit":10,"count":8,"delivery":"review","silent":true,"vision":true});
        let n = apply(
            "用本项目最近 1 条本地素材做一条 2 秒的 16:9 横屏短片，只用 1 个镜头，保留原声，先审片。",
            &mut a,
            false,
        )
        .unwrap();
        assert_eq!(n, Some(1));
        assert!(a.arr("localNumbers").is_empty());
        assert_eq!(a["localLimit"], 1);
        assert_eq!(a["count"], 1);
        assert_eq!(a["silent"], false);
        assert_eq!(a["vision"], false);
        assert_eq!(a["delivery"], "review");

        let mut a = json!({"localNumbers":[1],"numbers":[2]});
        apply("用最近一条本地素材中刚才列表的第一条做视频", &mut a, false).unwrap();
        assert_eq!(a["localNumbers"], json!([1]));
        assert_eq!(a["numbers"], json!([2]));
        apply("用最近一条本地素材做视频", &mut a, true).unwrap();
        assert_eq!(a["localNumbers"], json!([1]));
        apply("用最近三条本地素材做视频", &mut a, false).unwrap();
        assert_eq!(a["localNumbers"], json!([1]));
        assert_eq!(a["numbers"], json!([2]));
    }

    #[test]
    fn preserve_requested_vision_matching() {
        let mut a = json!({"vision":true});
        apply(
            "用最近一条本地素材做视频，只用一个镜头，启用图文检索",
            &mut a,
            false,
        )
        .unwrap();
        assert_eq!(a["vision"], true);
        a["queries"] = json!(["天空"]);
        apply(
            "用最近一条本地素材做视频，只用一个镜头，选择天空",
            &mut a,
            false,
        )
        .unwrap();
        assert_eq!(a["vision"], true);
    }

    #[test]
    fn audio_instructions_are_explicit_and_consistent() {
        let mut a = json!({"silent":false});
        apply("做视频，开头静音，标题「全片静音」", &mut a, false).unwrap();
        assert_eq!(a["silent"], false);
        apply("做视频，全片静音。", &mut a, false).unwrap();
        assert_eq!(a["silent"], true);
        apply("做视频，不要静音。", &mut a, false).unwrap();
        assert_eq!(a["silent"], false);
        assert!(apply("做视频，保留原声，静音。", &mut a, false).is_err());
    }

    #[test]
    fn title_with_punctuation_is_not_a_command() {
        let a = json!({"silent":false,"seconds":7,"count":1,"ratio":"16:9"});
        for user in [
            "做视频，标题「图「层」，静音，夜晚」。",
            "做视频，标题 'Bob's house,静音,夏日'。",
            "做视频，标题 ‘Bob’s house,静音,夏日’。",
            "做视频，书名《落日；静音；海湾》。",
            "做视频，片名是‘海风，静音，海浪’。",
            "做视频，标题『晴天，静音，晴天』。",
            r#"做视频，标题"风\"，静音，虫鸣"。"#,
            "做视频，静「风景」音。",
            "做视频，标题「夏天，静音，夜晚」。",
            "做视频，片名为“开场。做一条2秒竖屏短片。结束”。",
            r#"做视频，字幕写"一，二，共五个镜头，结束"。"#,
        ] {
            let mut b = a.clone();
            apply(user, &mut b, false).unwrap();
            assert_eq!(a, b, "{user}");
        }
        let mut b = a.clone();
        apply(
            "做视频，标题「片段，保留原声，结束」，全片静音。",
            &mut b,
            false,
        )
        .unwrap();
        assert_eq!(b["silent"], true);
        apply("做视频，标题 Bob's cat，保留原声。", &mut b, false).unwrap();
        assert_eq!(b, a);
    }

    #[test]
    fn no_new_collection_or_delivery_authority() {
        let mut a = json!({"maxDownloads":1,"delivery":"review","queries":["海边"]});
        apply(
            "用最近五条本地素材做一条 4 秒视频，2个镜头，依次是街景、海边。",
            &mut a,
            false,
        )
        .unwrap();
        assert_eq!(
            a,
            json!({"maxDownloads":1,"delivery":"review","queries":["海边"],"seconds":4.0,"count":2,"localLimit":5})
        );
    }
}
