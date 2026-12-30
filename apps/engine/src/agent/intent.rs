//! Positive authorizations are deliberately narrower than natural language.
//! Ambiguity must never silently increase a download or collection scope.
use crate::common::*;
use regex::Regex;
use std::collections::HashSet;
use unicode_normalization::UnicodeNormalization;
fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}
pub fn has(s: &str, pattern: &str) -> bool {
    re(&format!("(?i){pattern}")).is_match(s)
}
fn clean(s: &str) -> String {
    s.nfkc().collect::<String>().to_lowercase()
}
pub fn requested(s: &str, action: &str) -> bool {
    let s = clean(s);
    let action = re(&format!("(?i){action}"));
    if !action.is_match(&s) || has(&s, r"如何|怎么|教我|教程|怎样|是否|[?？]|为什么|\bhow\b")
    {
        return false;
    }
    let neg = re(r"不|别|禁止|无需|拒绝|并未|\b(do not|don['’]t|never|without|no)\b");
    !s.split(['，', '。', '！', '；', ',', '\n', ';', '!'])
        .any(|part| {
            neg.find(part)
                .is_some_and(|m| action.is_match(&part[m.start()..]))
        })
}
const LOCAL: &str = r"素材库|本地|本项目|这个项目|当前项目|项目(?:中的|里|的)素材|库里|库中|库内|已[有下载]+的?(素材|视频)|查库|我的素材|本机|\blibrary\b|\blocal\b";
const LOOK: &str = r"查|搜|找|看|列出|筛选|检索|匹配|有哪些|有没有|有多少|读取|访问|推荐|挑选|\b(find|show|search|list|look up|check)\b";
pub fn local(s: &str) -> bool {
    requested(s, LOCAL)
}
pub fn refers_to_project(s: &str) -> bool {
    has(
        &clean(s),
        r"(?:本项目|当前项目|这个项目)(?:的|里|中|全部|所有|素材|本地|最近|最新|内|原片|视频)",
    )
}
pub fn lookup(s: &str) -> bool {
    local(s) && requested(s, LOOK)
}
// Some providers copy scope words into the title field. Only override a
// filter for an explicit browse request with no topic or other restriction.
// Keep this separate from semantic queries and all write authorizations.
enum Browse {
    Library,
    Project,
}

fn browse(user: &str) -> Option<Browse> {
    let text = clean(user);
    let list = re(concat!(
        r"^\s*(?:请|帮我|请帮我)?(?:列出|查看|查询)(?:一下)?\s*",
        r"(?P<scope>本项目|这个项目|当前项目)?(?:中|里)?(?:的)?(?:全部|所有)?",
        r"(?:本地)?(?:素材|素材库)(?:列表)?",
        r"(?:,?\s*(?:不|无需)筛选关键词)?[。.!]?\s*$"
    ));
    let m = list.captures(&text).filter(|_| local(user))?;
    Some(if m.name("scope").is_some() {
        Browse::Project
    } else {
        Browse::Library
    })
}

pub fn library_keyword<'a>(user: &str, project: &str, keyword: &'a str) -> Result<&'a str> {
    if let Some(scope) = browse(user) {
        ensure!(
            matches!(scope, Browse::Library) || !project.is_empty(),
            "请先在工作台选择要查看的项目"
        );
        return Ok("");
    }
    ensure!(lookup(user), "仅在明确要求查询本地素材库时可用");
    Ok(keyword)
}

// Narrow the schemas shown to the model for unambiguous turns. This is
// only a routing hint. invoke() checks the arguments, intent, scope, budget
// and approval of every call, including any unadvertised tool.
pub const DELIVERY: &[&str] = &["production_status", "control_video"];
pub fn suggested_tools(user: &str) -> &'static [&'static str] {
    if browse(user).is_some() {
        return &["library_search"];
    }
    let s = clean(user);
    let draft = has(
        &s,
        r"粗剪|草稿|时间线|剪辑工程|\b(draft|rough cut|timeline)\b",
    );
    let film = has(&s, r"短片|审片|成片|影片|视频|\b(video|movie|preview)\b");
    let new = requested(
        &s,
        r"做|制作|生成|创建|合成|剪[成一个条段]|拼接|组装|\b(make|create|assemble)\b",
    );
    // Keep the full menu for compound instructions and explicit searches.
    if !has(
        &s,
        r"查询|搜索|查找|检索|列出|下载|换掉|替换|停止|暂停|取消|刷新|进度|重试|继续|分析",
    ) {
        if new && make(&s) {
            if film && !draft {
                return &["create_video"];
            }
            if draft && !has(&s, "审片|导出|交付") {
                return &["create_rough_cut"];
            }
        }
        if !new && requested(&s, "导出|交付|export") && has(&s, "确认|版本|当前|这条|这版")
        {
            return DELIVERY;
        }
    }
    tang_protocol::TOOLS
}

pub fn site_request(user: &str, a: &V) -> bool {
    let s = clean(user);
    if has(
        &s,
        r"不(要|用|需|允许)?(再)?(联网|上网|访问|查|搜)|禁止联网|只(查|看|要|搜|用)?本地|本地优先且不|offline|without (the )?internet",
    ) {
        return false;
    }
    let remote = has(&s, r"b\s*站|哔哩哔哩|bilibili|\bbv[a-z0-9]{10}");
    let lookup = requested(
        &s,
        r"搜|查|看|找|列出|推荐|热榜|排行|热门|投稿|详情|评论|search|find|show",
    );
    if !lookup || !remote {
        return false;
    }
    match a.s("kind") {
        "rank" | "hot" => remote && has(&s, "热|排行|榜|rank|hot"),
        _ => {
            let term = clean(a.s("query").trim());
            !term.is_empty()
                && (s.contains(&term) || a["kind"] == "detail" && supplied(user, a.s("query")))
        }
    }
}
pub fn make(s: &str) -> bool {
    requested(
        s,
        r"剪|制作|做|生成|创建|合成|拼接|组装|时间线|成片|\b(draft|edit|make|create)\b",
    ) && (!has(s, LOCAL) || local(s))
}
pub fn prior(s: &str) -> bool {
    has(
        &clean(s),
        r"上[一轮次]|之前|刚才|这些|这批|其中|第\s*[0-9一二三四五六七八九十两]|^.{0,6}前\s*[0-9一二三四五六七八九十两]+\s*[条个部段项]",
    )
}
pub fn declined(s: &str) -> bool {
    let (s, _) = references(s);
    has(
        &s,
        r"(不|别|禁止|无需|拒绝|\b(do not|don['’]t|never|without|no)\b)[^，,。;；\n!！]*(下[载到来]|抓取|保存|收集|补采|补充|联网|入库|放到|放进|存入|\bdownload\b|\bsave\b)|(?:仅|只)(想|要)?(搜|看|查询|列出)|\bsearch only\b|取消|暂停|停止|停下|停掉|停一停|中断|终止|撤销|撤回|算了|别执行|不用了|\b(cancel|pause|stop|abort)\b",
    )
}
pub fn cancel(s: &str) -> bool {
    let s = clean(s);
    let q = s.trim().trim_end_matches(['!', '.', '。']).trim();
    if has(
        q,
        r"^(please )?(cancel|abort|stop) (the |this |current )?(batch|downloads?|downloading)$",
    ) {
        return true;
    }
    let q = q.split_whitespace().collect::<String>();
    let s = re("^(麻烦你?|请你?|帮我|帮忙|先|立即|马上|现在|直接)+").replace(&q, "");
    let stop = "(停(止|下|掉|一停)?|取消|中断|终止)(一下|掉)?";
    let batch="(刚才|当前|正在进行的)?(这|那|本|该)?一?(批次?|次|个)?的?(后台)?(下载|抓取|收集)?(任务|队列)?";
    has(&s, "^别再?下(载|了)?了?$")
        || has(&s, "批|下载|抓取|收集")
            && has(&s, &format!("^({stop}{batch}|(把|将)?{batch}{stop})$"))
}
pub fn reference(row: &V) -> Result<String> {
    let bv = row.field("bvid")?;
    ensure!(re("^BV[a-zA-Z0-9]{10}$").is_match(bv), "作品编号无效");
    let n = row.range("page", 1, 1, 99999)?;
    Ok(if n > 1 {
        format!("{bv}:{n}")
    } else {
        bv.to_string()
    })
}
pub fn identity(s: &str) -> Option<String> {
    if let Some(m) = re(r"^(BV[a-zA-Z0-9]{10})(?::([1-9][0-9]{0,4}))?$").captures(s) {
        return Some(format!(
            "{}:{}",
            &m[1],
            m.get(2).map_or("1", |v| v.as_str())
        ));
    }
    let u = url::Url::parse(s).ok()?;
    if !matches!(u.scheme(), "http" | "https") || !u.username().is_empty() || u.password().is_some()
    {
        return None;
    }
    let host = u.host_str()?;
    if (host == "bilibili.com" || host.ends_with(".bilibili.com")) && u.port().is_none() {
        if let Some(m) = re("^/video/(BV[a-zA-Z0-9]{10})/?$").captures(u.path()) {
            let mut pages = u
                .query_pairs()
                .filter(|(k, _)| k == "p")
                .map(|(_, v)| v.into_owned());
            let page = pages.next().unwrap_or_else(|| "1".into());
            if pages.next().is_some() || !re("^[1-9][0-9]{0,4}$").is_match(&page) {
                return None;
            }
            return Some(format!("{}:{page}", &m[1]));
        }
    }
    Some(s.to_string())
}
fn references(s: &str) -> (String, Vec<String>) {
    let mut refs = vec![];
    let remaining = re(r#"(?i)https?://[^\s<>"'，。；！？、（）【】“”‘’]+"#).replace_all(
        s,
        |cap: &regex::Captures| {
            refs.push(
                cap[0]
                    .trim_end_matches(['.', ',', ';', '!', '?', ')', ']'])
                    .to_string(),
            );
            " @ "
        },
    );
    let mut out = String::new();
    let mut start = 0;
    for m in re(r"BV[a-zA-Z0-9]{10}(?:[:：][1-9]\d{0,4})?").find_iter(&remaining) {
        if remaining[..m.start()].ends_with(|c: char| c.is_ascii_alphanumeric() || "_/".contains(c))
            || remaining[m.end()..]
                .starts_with(|c: char| c.is_ascii_alphanumeric() || "_/:：?".contains(c))
        {
            continue;
        }
        refs.push(m.as_str().replace('：', ":"));
        out.push_str(&remaining[start..m.start()]);
        out.push('@');
        start = m.end();
    }
    out.push_str(&remaining[start..]);
    (clean(&out), refs)
}
pub fn supplied(s: &str, link: &str) -> bool {
    let Some(key) = identity(link) else {
        return false;
    };
    references(s)
        .1
        .iter()
        .any(|v| v == link || link.starts_with("BV") && identity(v).as_ref() == Some(&key))
}
pub(super) fn number(s: &str) -> usize {
    if let Ok(n) = s.parse::<usize>() {
        return n;
    }
    let s = s.replace('两', "二");
    let digit = |s: &str| {
        if s.chars().count() == 1 {
            "零一二三四五六七八九"
                .chars()
                .position(|v| s.starts_with(v))
                .unwrap_or(0)
        } else {
            0
        }
    };
    if let Some((a, b)) = s.split_once('十') {
        let left = if a.is_empty() { 1 } else { digit(a) };
        let right = digit(b);
        if left == 0 || !b.is_empty() && right == 0 {
            return 0;
        }
        return left * 10 + right;
    }
    digit(&s)
}
// Match a cardinal bound only. In "下载第1条和第2条" neither ordinal
// is a limit. A distinct supplement allowance does not pay for user URLs.
fn limits(user: &str) -> (Option<usize>, Option<usize>) {
    let s = references(user).0.replace('零', "0");
    let mut total = None;
    let mut extra = None;
    let re_num = re(
        r"(最多|至多|上限|不超过|补(?:充|采|齐|足|全)?|下载|收集)([^\d第零一二三四五六七八九十两，,。；;]{0,18})([0-9一二三四五六七八九十两]+)\s*[条个部段项]",
    );
    for m in re_num.captures_iter(&s) {
        let limit = number(&m[3]);
        let prefix = &s[..m.get(0).unwrap().start()];
        let added = has(&m[0], "额外|补|再|另") || has(prefix, "(再|另外|额外|补采|补充)\\s*$");
        let bound = if added { &mut extra } else { &mut total };
        *bound = Some(bound.map_or(limit, |v: usize| v.min(limit)));
    }
    (total, extra)
}
pub fn permitted_count(user: &str, explicit: usize, fill: usize) -> bool {
    let (total, extra) = limits(user);
    total.is_none_or(|n| explicit.saturating_add(fill) <= n)
        && extra.is_none_or(|n| fill <= n && (fill > 0 || explicit <= n))
}
pub fn exact(user: &str, links: &[String], rows: &[V], category: &str) -> bool {
    if declined(user) || links.is_empty() || links.len() > 30 {
        return false;
    }
    let Some(want) = links
        .iter()
        .map(|v| identity(v))
        .collect::<Option<HashSet<_>>>()
    else {
        return false;
    };
    if want.len() != links.len() {
        return false;
    }
    let (rest, refs) = references(user);
    let s = rest
        .trim()
        .trim_end_matches(['。', '!', '.'])
        .split_whitespace()
        .collect::<String>();
    let s = re("^(请你?|麻烦你?|帮我|帮忙|先|立即|现在|直接|please)+").replace(&s, "");
    let mut body = s.as_ref();
    let mut destination = false;
    let dest = re(
        r#"(?P<verb>放到|放进|存入|下载到|保存到|到)(?:「([^」]+)」|“([^”]+)”|"([^"]+)"|([\p{L}\p{N}_-]{1,50}))$"#,
    );
    if let Some(m) = dest.captures(body) {
        let plain = m.get(5).is_some();
        if plain
            && (!body.starts_with(['把', '将'])
                || !matches!(&m[1], "放到" | "放进" | "存入")
                || has(&m[5], "哪|什么|啥|几|多少|何处|了|呢|么|成功|完成"))
        {
            return false;
        }
        let name = (2..6).find_map(|i| m.get(i)).unwrap().as_str();
        if clean(category) != name {
            return false;
        }
        destination = &m[1] != "到";
        body = &body[..m.get(0).unwrap().start()];
    }
    if !destination && body == s.as_ref() && category != "助手收集" {
        return false;
    }
    let stripped = re("^(把|将)?(刚才的?|上次的?|这些|这批|其中的?)?").replace(body, "");
    let Some(m)=re(r"^(下载|抓取|保存|收集|入库|download|save)?(.+?)(下载|抓取|保存|收集|入库|下|download|save)?(下来|吧)?$").captures(&stripped)else{return false};
    if [m.get(1).is_some(), m.get(3).is_some(), destination]
        .into_iter()
        .filter(|x| *x)
        .count()
        != 1
    {
        return false;
    }
    let spec = &m[2];
    if !refs.is_empty() {
        return has(spec, "^@([、,和及与]?@)*$")
            && refs
                .iter()
                .map(|v| identity(v))
                .collect::<Option<HashSet<_>>>()
                .as_ref()
                == Some(&want)
            && links.iter().all(|s| supplied(user, s));
    }
    let mut indices = HashSet::new();
    if matches!(spec, "全部" | "所有" | "都") {
        indices.extend(1..=rows.len());
    } else if let Some(m) = re("^前([0-9一二三四五六七八九十两]+)[条个部段项]$").captures(spec)
    {
        let n = number(&m[1]);
        if n > 30 {
            return false;
        }
        indices.extend(1..=n);
    } else {
        if !has(
            spec,
            r"^第[0-9一二三四五六七八九十两]+[条个部段项]?([、,和及与]第?[0-9一二三四五六七八九十两]+[条个部段项]?)*$",
        ) {
            return false;
        }
        for m in re("[0-9一二三四五六七八九十两]+").find_iter(spec) {
            indices.insert(number(m.as_str()));
        }
    }
    indices.len() == links.len()
        && indices.into_iter().all(|n| {
            n > 0
                && rows
                    .get(n - 1)
                    .and_then(|r| reference(r).ok())
                    .and_then(|r| identity(&r))
                    .is_some_and(|v| want.contains(&v))
        })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tools_follow_the_current_request() {
        assert_eq!(
            suggested_tools("列出本项目的所有本地素材。"),
            &["library_search"]
        );
        assert_eq!(
            suggested_tools("用刚才的本地视频创建粗剪草稿"),
            &["create_rough_cut"]
        );
        assert_eq!(
            suggested_tools("用本地素材做一条 30 秒短片，先审片"),
            &["create_video"]
        );
        assert_eq!(
            suggested_tools("确认导出当前版本的成片。"),
            &["production_status", "control_video"]
        );
        for user in [
            "只讨论怎么做短片",
            "先列出本地视频，再做短片",
            "创建粗剪并导出",
            "查看制作进度",
        ] {
            assert_eq!(suggested_tools(user), tang_protocol::TOOLS);
        }
    }
    #[test]
    fn library_filter_respects_scope_and_topic() {
        for user in [
            "列出本项目的所有本地素材。",
            "请列出本项目的全部本地素材，不筛选关键词。",
            "列出本项目中的本地素材",
            "请查看本地素材库",
        ] {
            assert_eq!(library_keyword(user, "project", "本项目").unwrap(), "");
        }
        assert!(library_keyword("列出本项目的所有本地素材", "", "").is_err());
        for (user, term) in [
            ("查找本项目的街景素材", "街景"),
            ("查看本地素材库中标题是「本项目」的素材", "本项目"),
            ("列出本地素材里的咖啡店", "咖啡店"),
        ] {
            assert_eq!(library_keyword(user, "project", term).unwrap(), term);
        }
        for user in [
            "别查看本地素材",
            "如何查看本地素材",
            "列出视频",
            "仅查看页面",
        ] {
            assert!(library_keyword(user, "project", "").is_err());
        }
    }
    #[test]
    fn no_prefix_authorization() {
        let bv = "BV0000000002";
        let rows = (1..=4)
            .map(|i| json!({"bvid":bv,"page":i}))
            .collect::<Vec<_>>();
        let links = ["BV0000000002:2".into(), "BV0000000002:4".into()];
        for s in [
            "下载第2、4条",
            "把第2和第4条放到城市空镜",
            "保存第二和第四个",
            "入库第 ２、４ 条",
            "下载第2条和第4条",
            "第2、4条存入「城市空镜」",
            "下载 BV0000000002:2 和 BV0000000002:4",
        ] {
            assert!(
                exact(
                    s,
                    &links,
                    &rows,
                    if s.contains("城市空镜") {
                        "城市空镜"
                    } else {
                        "助手收集"
                    }
                ),
                "{s}"
            )
        }
        for s in [
            "下载第2到4条",
            "下载第2、4条吗",
            "不要下载第2、4条",
            "我说过下载第2、4条",
            "第2、4条存入「别处」",
        ] {
            assert!(!exact(s, &links, &rows, "城市空镜"), "{s}")
        }
        assert!(supplied(
            "下载 https://www.bilibili.com/video/BV0000000002/?p=4。",
            "BV0000000002:4"
        ));
        assert!(!supplied(
            "下载 https://www.bilibili.com/video/BV0000000002/?p=4。",
            bv
        ));
        assert!(!supplied("下载 BV0000000002:20", "BV0000000002:2"));
        assert!(cancel("请把刚才那批下载取消"));
        assert!(!cancel("暂停播放"));
        assert!(!cancel("停止回复"));
        assert_eq!(limits("缺素材时最多从 B 站补两条"), (None, Some(2)));
    }
    #[test]
    fn download_limits() {
        assert!(permitted_count("下载第 1 条和第 2 条", 2, 0));
        assert!(permitted_count("下载第2、4条", 2, 0));
        assert!(!permitted_count("B 站最多下载两条", 1, 2));
        assert!(permitted_count(
            "使用指定链接，缺素材时最多从 B 站补两条",
            1,
            2
        ));
        assert!(!permitted_count("指定作品。额外下载一条", 1, 2));
        assert!(!permitted_count("最多 ２ 条，缺口补两条", 1, 2));
        assert!(!permitted_count("最多0条", 1, 0));
        assert!(!permitted_count("最多补0条", 0, 1));
        assert!(!permitted_count("最多补二三条", 0, 1));
        assert_eq!(limits("最多收集十二条，额外再补两个"), (Some(12), Some(2)));
    }
    #[test]
    fn exact_selection_table() {
        let bv = "BV0000000002";
        let url = format!("https://www.bilibili.com/video/{bv}");
        let rows = (1..=4)
            .map(|p| json!({"bvid":bv,"page":p}))
            .collect::<Vec<_>>();
        let make = |pages: &[usize]| {
            pages
                .iter()
                .map(|&i| reference(&rows[i - 1]).unwrap())
                .collect::<Vec<_>>()
        };
        let first = make(&[1, 2]);
        let second = make(&[2]);
        let pair = make(&[2, 4]);
        let one = make(&[1]);
        let test = |s: &str, list: &[String]| exact(s, list, &rows, "助手收集");
        for (user, submitted) in [
            ("BV0000000002:20", "BV0000000002:2"),
            ("BV0000000002:20", bv),
            ("BV0000000002A", bv),
            ("https://example.com/BV0000000002", bv),
            ("https://v.douyin.com/abcde/", "https://v.douyin.com/abc"),
            ("BV0000000002:2 和 BV0000000002:4", "BV0000000002:2"),
        ] {
            assert!(
                !test(&format!("请下载 {user}"), &[submitted.into()]),
                "{user}"
            );
        }
        for (user, submitted) in [("/?p=20", "/?p=2"), ("/?p=2", ""), ("/?p=2&p=1", "/?p=1")] {
            assert!(!test(
                &format!("下载 {url}{user}"),
                &[format!("{url}{submitted}")]
            ));
        }
        assert!(!test(&format!("请下载 {url}?p=2"), &one));
        for v in [
            bv.to_string(),
            second[0].clone(),
            format!("{url}/?p=2"),
            "https://v.douyin.com/abcde/".to_owned(),
        ] {
            assert!(
                test(&format!("请下载 {v}。"), std::slice::from_ref(&v)),
                "{v}"
            );
        }
        assert!(test(&format!("下载 {url}/?p=2"), &second));
        assert!(test(
            "下载 BV0000000002:2 和 BV0000000002:4",
            &make(&[4, 2])
        ));
        for s in [
            "不要把第2条放到素材库",
            "先别存入第2条",
            "不要将第2条入库",
            "如何下载第2条",
            "怎么下载第2条？",
            "能否解释怎么下载第2条",
            "不需要下载第2条",
            "不要再保存第2条",
            "下载第2到4条",
            "保存第2-4条",
            "下载第2条之外的作品",
            "download nothing except the first",
            "do not save 第2条",
            "除第2条外，其余全部下载",
            "下载倒数第2条",
            "我上次下载第2条了吗？",
            "第2条下载进度怎么样了",
            "第2条能下载吗",
            "先下载第2条和前两条",
            "下载第2条的字幕",
            "第2条之前下载失败的原因",
            "下载第二三条",
            "下载 BV0000000002:2 好了没",
        ] {
            assert!(!test(s, &second), "{s}");
        }
        for s in [
            "下载最后两条",
            "帮我保存后2个",
            "下载第2条还是第1条",
            "下载第1条或第2条",
            "下载前两条中的一条",
            "下载两个符合要求的视频",
        ] {
            assert!(!test(s, &first), "{s}");
        }
        for s in [
            "下载第1条和最后一条",
            "把第2条和 BV0000000002 也下载下来",
            "下载前两条和 BV0000000002",
        ] {
            assert!(!test(s, &one), "{s}");
        }
        let link = "https://example.org/download/123";
        assert!(!test(link, &[link.to_owned()]));
        for s in ["保存前两条", "帮我下载第 1 和第 2 条", "下载前2个"] {
            assert!(test(s, &first), "{s}")
        }
        for s in [
            "取消下载第2、4条",
            "停止下载第2、4条",
            "暂停下载第2、4条",
            "第2、4条的下载取消掉",
            "下载第2、4条就算了",
            "下载第2、4条，先别执行",
            "cancel download 第2、4条",
            "不要把第2条放到素材库",
            "先别存入第2条",
            "只搜索，不下载",
            "do not save these",
            "不需要下载第2条",
        ] {
            assert!(declined(s) && !test(s, &pair), "{s}");
        }
        for s in [
            "第2、4条下载好了没",
            "第2、4条下载完了么",
            "第2、4条下载好了",
            "下载第2、4条是什么意思",
            "第2、4条下载到哪里了",
            "第2、4条下载到哪了",
            "第2、4条下载到一半了",
            "第2、4条下载到了",
            "第2、4条下载到百分之多少了",
            "第2、4条放到哪了",
            "第2、4条放到什么位置",
            "第2、4条放进哪个项目了",
            "把第2、4条放到哪",
            "把第2、4条存入啥目录",
            "第2、4条存入成功了",
            "第2、4条存入一半就停了",
        ] {
            assert!(!test(s, &pair), "{s}");
        }
        for s in [
            "把第 2、4 条下载到「城市空镜」。",
            "把第2、4条放到城市空镜",
            "第2、4条存入「城市空镜」",
            "下载第2、4条到“城市空镜”",
        ] {
            assert!(
                exact(s, &pair, &rows, "城市空镜") && !exact(s, &pair, &rows, "新素材"),
                "{s}"
            );
        }
        for s in [
            "取消这批了吗？",
            "这批下载为什么停止了",
            "下载停了吗",
            "暂停播放",
            "停止回复",
            "停止",
            "请问何时取消这批",
            "我没说要取消这批",
            "这批已取消",
            "如果太慢就取消这批",
            "was this batch cancelled?",
        ] {
            assert!(!cancel(s), "{s}")
        }
        for s in [
            "取消这批",
            "请停止下载",
            "帮我取消这批下载",
            "别再下了",
            "请把刚才那批下载取消",
            "stop downloading",
            "cancel this batch",
        ] {
            assert!(cancel(s), "{s}")
        }
    }
}
