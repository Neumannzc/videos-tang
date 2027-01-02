use super::{intent::*, tools, Conversation, Turn};
use crate::{common::*, task::Lane};
fn fits(schema: &V, v: &V) -> bool {
    if let Some(s) = schema.get("const") {
        return s == v;
    }
    if schema["anyOf"].is_array() {
        return schema.arr("anyOf").iter().any(|s| fits(s, v));
    }
    match schema.s("type") {
        "object" => v.as_object().is_some_and(|map| {
            schema
                .arr("required")
                .iter()
                .all(|key| map.contains_key(key.as_str().unwrap()))
                && map.iter().all(|(k, v)| fits(&schema["properties"][k], v))
        }),
        "integer" | "number" => {
            (schema["type"] != "integer" || v.is_i64())
                && v.as_f64().is_some_and(|n| {
                    n >= schema.f("minimum", -1e9) && n <= schema.f("maximum", 1e9)
                })
        }
        "array" => v.as_array().is_some_and(|a| {
            a.len() <= schema.n("maxItems", 30) as usize
                && a.iter().all(|v| fits(&schema["items"], v))
        }),
        "string" => v.as_str().is_some_and(|s| {
            !s.contains('\0')
                && s.chars().count() <= schema.n("maxLength", 2048) as usize
                && (schema["pattern"].is_null() || valid_id(s))
        }),
        "boolean" => v.is_boolean(),
        _ => false,
    }
}
fn selected<'a>(numbers: &[V], rows: &'a [V]) -> Result<Vec<&'a V>> {
    let mut ret = vec![];
    for n in numbers {
        let i = n
            .as_u64()
            .and_then(|n| n.checked_sub(1))
            .context("序号无效")? as usize;
        let row = rows.get(i).context("上次列表中没有这个序号")?;
        if !ret.contains(&row) {
            ret.push(row);
        }
    }
    Ok(ret)
}
fn timecode(ms: i64) -> String {
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3600000,
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}
fn clean_task(j: &V) -> V {
    fields(j, &["id", "batch", "state", "stage", "progress"])
}
fn describe(p: &V) -> V {
    let mut out = fields(
        p,
        &[
            "id",
            "state",
            "progress",
            "phase",
            "revision",
            "currentRevision",
        ],
    );
    let clips=p.arr("decisions").iter().enumerate().map(|(n,d)|json!({"number":n+1,"locked":d["locked"],"label":d["chosen"]["label"],
 "startMs":d["start"],"durationMs":d["length"],"alternatives":d.arr("alternatives").iter().enumerate().map(|(n,a)|json!({"number":n+1,"label":a["label"]})).collect::<Vec<_>>()})).collect::<Vec<_>>();
    merge(
        &mut out,
        json!({"durationMs":p["duration"],"delivered":p["output"].is_object(),"clips":clips,
 "sourceFailures":p.arr("sources").iter().filter(|s|s["analysis"]["state"]=="error"||s["download"]["state"]=="error").count(),
 "gaps":p["gaps"],"shortfallMs":p["shortfallMs"],"captionReview":p.arr("captionReview").len()}),
    );
    out
}
impl Conversation<'_> {
    pub(super) fn invoke(&self, t: &mut Turn, name: &str, a: &V, item: &mut V) -> Result<V> {
        let tool = tools()
            .iter()
            .find(|v| v["name"] == name)
            .context("不支持的助手工具")?;
        ensure!(fits(&tool["parameters"], a), "参数超出工具允许范围");
        if matches!(
            name,
            "library_search"
                | "semantic_search"
                | "create_video"
                | "create_rough_cut"
                | "analyze_assets"
        ) {
            ensure!(
                !self.project.is_empty() || !refers_to_project(&t.user),
                "请先在工作台选择要使用的项目"
            );
        }
        let e = self.e;
        match name {
            "bili_search" => {
                ensure!(!t.limited, "本轮站点限流，请暂停查询");
                ensure!(site_request(&t.user, a), "请指明要在 B 站查询的内容");
                let rows = e.query(a, self.c)?;
                let rows = rows.as_array().context("站点数据无效")?;
                if !t.pinned || t.rows.is_empty() {
                    t.rows = rows.clone();
                }
                merge(
                    item,
                    json!({"text":format!("B 站 · {} 条结果",rows.len()),"results":rows}),
                );
                Ok(V::Array(
                    rows.iter()
                        .enumerate()
                        .map(|(i, v)| {
                            let mut result = fields(
                                v,
                                &["title", "bvid", "page", "author", "published", "views"],
                            );
                            merge(
                                &mut result,
                                json!({"number":i+1,"exists":v["local"].is_string()}),
                            );
                            if a["kind"] == "detail" {
                                result["comments"] = v["comments"].clone();
                            }
                            result
                        })
                        .collect(),
                ))
            }
            "library_search" => {
                let keyword = library_keyword(&t.user, self.project, a.s("keyword"))?;
                let rows = e.catalog_action(
                    name,
                    &json!({"keyword":keyword,"limit":12,"project":self.project}),
                )?;
                let rows = rows.as_array().unwrap();
                let results=rows.iter().map(|r|json!({"title":r["title"],"local":r["id"],"bvid":r.s("bvid"),"page":r.n("page",1),"url":r.s("url"),"author":r.s("author")})).collect::<Vec<_>>();
                if !t.pinned || t.local.is_empty() {
                    t.local = results.clone();
                }
                merge(
                    item,
                    json!({"text":format!("本地素材 · {} 条结果",rows.len()),"results":results}),
                );
                Ok(V::Array(
                    rows.iter()
                        .map(|r| fields(r, &["title", "topic", "kind", "duration"]))
                        .collect(),
                ))
            }
            "semantic_search" => {
                ensure!(lookup(&t.user), "仅在明确要求查询本地素材时使用镜头搜索");
                let _slot = e.jobs.enter(Lane::Analyze, self.c)?;
                let rows=e.find(&[a.field("query")?.into()],&json!({"clean":true,"unique":true,"max":a.n("limit",12),"project":self.project}),self.c)?.remove(0);
                let hits = rows
                    .iter()
                    .map(|r| fields(r, &["asset", "title", "start", "end", "label"]))
                    .collect::<Vec<_>>();
                if !t.pinned || t.hits.is_empty() {
                    t.hits = hits.clone();
                }
                merge(
                    item,
                    json!({"text":format!("本地镜头 · {} 条匹配",hits.len()),"hits":hits}),
                );
                Ok(V::Array(rows.iter().enumerate().map(|(i,r)|json!({"number":i+1,"startMs":r["start"],"endMs":r["end"],"summary":r["label"]})).collect()))
            }
            "task_status" | "cancel_batch" => {
                let jobs = e
                    .jobs_list()?
                    .into_iter()
                    .filter(|j| {
                        j["session"] == self.session
                            && j.s("project") == self.project
                            && j["kind"] == "download"
                            && j["workflow"].is_null()
                            && (a.s("batch").is_empty() || j["batch"] == a["batch"])
                    })
                    .collect::<Vec<_>>();
                if name == "cancel_batch" {
                    ensure!(
                        cancel(&t.user) && !jobs.is_empty(),
                        "需要用户明确指定本会话的下载批次"
                    );
                    let batch = id(a.s("batch"))?;
                    self.c.check()?;
                    e.jobs.stop(batch, false, 2);
                    item["text"] = json!("已通知取消未完成的下载");
                    return Ok(json!({"cancelled":batch}));
                }
                merge(
                    item,
                    json!({"text":format!("本会话 · {} 个下载任务",jobs.len()),"jobs":jobs.iter().take(20).map(|r|&r["id"]).collect::<Vec<_>>()}),
                );
                Ok(V::Array(jobs.iter().take(20).map(clean_task).collect()))
            }
            "submit_download" => self.download(t, a, item),
            "create_rough_cut" => self.rough(t, a, item),
            "create_video" | "analyze_assets" => self.produce(t, a, item, name == "analyze_assets"),
            "production_status" | "control_video" | "edit_video" => self.manage(t, name, a, item),
            _ => bail!("不支持的工具"),
        }
    }
    fn download(&self, t: &mut Turn, a: &V, item: &mut V) -> Result<V> {
        ensure!(
            !t.denied && !declined(&t.user),
            "用户未授权下载，请勿再次提交"
        );
        ensure!(!t.limited, "本轮站点限流");
        ensure!(!t.submitted, "已经提交本轮下载");
        let mut links = selected(a.arr("numbers"), &t.rows)?
            .into_iter()
            .map(reference)
            .collect::<Result<Vec<_>>>()?;
        let matching = |s: &str| {
            t.rows.iter().find(|r| {
                reference(r)
                    .ok()
                    .and_then(|r| identity(&r))
                    .is_some_and(|key| Some(key) == identity(s))
            })
        };
        for v in a.arr("links") {
            let s = v.as_str().unwrap().trim();
            if supplied(&t.user, s) {
                links.push(s.to_string());
            } else {
                links.push(reference(
                    matching(s).context("仅可使用用户给出的作品链接或上一次搜索结果")?,
                )?);
            }
        }
        ensure!(
            (1..=30).contains(&links.len()),
            "请指定 1 至 30 条明确的作品"
        );
        ensure!(
            permitted_count(&t.user, links.len(), 0),
            "超出用户指定的下载数量"
        );
        let category = crate::catalog::component(a.name("category", "助手收集"), 48)?;
        if self.confirm || !exact(&t.user, &links, &t.rows, category) {
            let titles = links
                .iter()
                .map(|s| matching(s).map(|r| r.s("title")).unwrap_or("").to_string())
                .collect::<Vec<_>>();
            self.approve(
                t,
                "download",
                json!({"titles":titles,"links":links,"category":category}),
            )?;
        }
        self.c.check()?;
        let jobs=self.e.catalog_action("submit_download",&json!({"links":links,"category":category,"session":self.session,"project":self.project}))?;
        let jobs = jobs.as_array().unwrap();
        t.submitted = true;
        merge(
            item,
            json!({"text":format!("已提交 {} 个下载任务",jobs.len()),"jobs":jobs.iter().map(|j|&j["id"]).collect::<Vec<_>>()}),
        );
        Ok(V::Array(jobs.iter().map(clean_task).collect()))
    }
    fn check_project(&self, ids: &[V]) -> Result<()> {
        if !self.project.is_empty() && !ids.is_empty() {
            let scope = self
                .e
                .matching(&json!({"project":self.project,"ids":ids}))?;
            ensure!(
                ids.iter().all(|k| scope.iter().any(|v| &v["id"] == k)),
                "所选素材不属于当前项目"
            );
        }
        Ok(())
    }
    fn rough(&self, t: &mut Turn, a: &V, item: &mut V) -> Result<V> {
        ensure!(make(&t.user), "需要明确要求创建剪辑工程");
        let chosen = selected(a.arr("numbers"), &t.hits)?;
        ensure!(
            local(&t.user) || !chosen.is_empty() && prior(&t.user),
            "请明确使用本地素材或上次镜头序号"
        );
        let ids = chosen
            .iter()
            .map(|r| r["asset"].clone())
            .collect::<Vec<_>>();
        self.check_project(&ids)?;
        let mut options = a.clone();
        merge(
            &mut options,
            json!({"chosen":chosen,"silent":a.b("silent"),"count":a.n("count",if chosen.is_empty(){8}else{chosen.len() as i64}),"project":self.project}),
        );
        let plan = {
            let _slot = self.e.jobs.enter(Lane::Analyze, self.c)?;
            self.e.rough_plan(&options, self.c)?
        };
        let links = plan
            .arr("shots")
            .iter()
            .map(|v| {
                format!(
                    "{} · {} – {}",
                    v.s("label"),
                    timecode(v.n("usedStart", 0)),
                    timecode(v.n("usedEnd", 0))
                )
            })
            .collect::<Vec<_>>();
        let category = format!(
            "{} · {} · {:.2} 秒 · {}{}",
            plan["film"].s("name"),
            a.name("ratio", "9:16"),
            plan.f("actual", 0.) / 1000.,
            if a.b("silent") {
                "静音"
            } else {
                "保留原声"
            },
            if a.b("captions") { " · 字幕" } else { "" }
        );
        self.approve(t,"rough",json!({"draft":true,"category":category,"links":links,"titles":plan.arr("shots").iter().map(|v|&v["title"]).collect::<Vec<_>>()}))?;
        self.check_project(
            &plan
                .arr("shots")
                .iter()
                .map(|v| v["asset"].clone())
                .collect::<Vec<_>>(),
        )?;
        let f = self
            .e
            .studio_action("create_rough_cut", &json!({"film":plan["film"]}))?;
        merge(
            item,
            json!({"text":format!("已创建工程「{}」 · {} 个镜头",f.s("name"),links.len()),"film":f["id"]}),
        );
        Ok(
            json!({"created":true,"editable":true,"exported":false,"shots":links.len(),"seconds":plan.f("actual",0.)/1000.,"notes":plan["notes"]}),
        )
    }
    fn produce(&self, t: &mut Turn, a: &V, item: &mut V, analyze: bool) -> Result<V> {
        let user = t.user.clone();
        let e = self.e;
        ensure!(
            if analyze {
                requested(&user, "分析|识别|建立索引|analy[sz]e|index")
            } else {
                make(&user)
            },
            "需要明确提出本次制作或分析要求"
        );
        let mut resolved = a.clone();
        let recent = if analyze {
            None
        } else {
            super::constraints::apply(&user, &mut resolved, !t.local.is_empty())?
        };
        let a = &resolved;
        let mut links = vec![];
        for s in a.arr("links") {
            let link = s.as_str().unwrap();
            ensure!(
                supplied(&user, link),
                "只能使用本条消息中明确提供的作品链接"
            );
            links.push(link.to_string());
        }
        for r in selected(a.arr("numbers"), &t.rows)? {
            ensure!(prior(&user), "请指明最近一次 B 站结果中的序号");
            links.push(reference(r)?);
        }
        let max = a.n("maxDownloads", 0);
        let downloads = max > 0 || !links.is_empty();
        ensure!(
            !downloads || !t.submitted,
            "本轮已提交下载，不能重复占用下载额度"
        );
        ensure!(
            permitted_count(&user, links.len(), max as usize),
            "超出本次允许的下载数量"
        );
        if max > 0 {
            ensure!(
                has(&user, r"B\s*站|哔哩哔哩|bilibili") && requested(&user, "补|搜集|下载|收集"),
                "需要明确允许从 B 站按缺口补充素材"
            );
        }
        ensure!(
            max == 0 && links.is_empty() || !t.limited && !declined(&user),
            "未授权下载或站点正在限流"
        );
        let mut ids = vec![];
        let mut titles = vec![];
        for r in selected(a.arr("localNumbers"), &t.local)? {
            ensure!(local(&user) || prior(&user), "请明确指定本地素材库范围");
            ids.push(r["local"].clone());
            titles.push(e.asset(r.s("local"))?["title"].clone());
        }
        if recent.is_some() || (ids.is_empty() && local(&user)) {
            let rows = e.available_assets(
                &json!({"project":self.project}),
                !analyze,
                0,
                a.n("localLimit", 10) as usize,
            )?;
            if !ids.is_empty() {
                ensure!(
                    ids.iter().all(|id| rows.iter().any(|v| v["id"] == *id)),
                    "所选编号超出本次指定的最近素材范围"
                );
            } else {
                for v in rows {
                    ids.push(v["id"].clone());
                    titles.push(v["title"].clone());
                }
            }
        }
        self.check_project(&ids)?;
        if analyze {
            ensure!(!ids.is_empty(), "请明确要求分析本地素材");
            let vision = a["vision"].as_bool().unwrap_or(true);
            let desc = format!(
                "{} 条本地素材 · {}{}",
                ids.len(),
                if vision { "画面语义" } else { "切镜" },
                if a.b("voice") { " · 语音识别" } else { "" }
            );
            self.approve(
                t,
                "analysis",
                json!({"action":"开始分析","category":desc,"links":titles,"titles":[]}),
            )?;
            self.check_project(&ids)?;
            let jobs=e.analysis_action("analyze_assets",&json!({"ids":ids,"vision":vision,"voice":a.b("voice"),"project":self.project,"session":self.session}))?;
            let jobs = jobs.as_array().unwrap();
            merge(
                item,
                json!({"text":format!("已提交 {} 条本地分析任务",jobs.len()),"jobs":jobs.iter().map(|j|&j["id"]).collect::<Vec<_>>()}),
            );
            return Ok(json!({"batch":jobs[0]["batch"],"submitted":jobs.len()}));
        }
        let direct = a["delivery"] == "export";
        ensure!(
            !direct || requested(&user, "导出|交付|export|直出") && !has(&user, "先审|先看|审片后"),
            "用户未明确要求直接导出，应先生成审片"
        );
        let mut req = fields(
            a,
            &[
                "name",
                "count",
                "seconds",
                "ratio",
                "queries",
                "title",
                "silent",
                "vision",
                "fade",
                "captions",
                "maxDownloads",
                "delivery",
                "mustUseAll",
            ],
        );
        let required = selected(a.arr("requiredLocalNumbers"), &ids)?;
        ensure!(
            !has(
                &user,
                r"(全部|都要|均要|每条|每个)(?:原片|素材|视频|镜头|作品|都|均|要|必须|需要|得|分别|完整|也)*(用到|用上|出现|入片|出镜|包含|使用|入选|保留)"
            ) || a.b("mustUseAll"),
            "用户明确要求全部入片，请选择全部必用"
        );
        merge(
            &mut req,
            json!({"requiredIds":required,"ids":ids,"links":links,"project":self.project}),
        );
        if let Some(n) = a["firstLocalNumber"].as_u64() {
            req["firstAsset"] = ids
                .get(n as usize - 1)
                .context("指定开头不在候选中")?
                .clone();
        }
        ensure!(
            !has(&user, "指定的?原片|指定的?素材")
                || !req.s("firstAsset").is_empty()
                || !required.is_empty()
                || req.b("mustUseAll")
                || !links.is_empty(),
            "需要明确指定必用原片的序号"
        );
        let spec = e.brief(&req)?;
        let category = format!(
            "{} · {} 秒 · {} 个镜头 · {} · {}{}",
            spec.s("name"),
            spec.f("seconds", 30.),
            spec["count"],
            spec.s("ratio"),
            if spec.b("silent") {
                "静音"
            } else {
                "保留原声"
            },
            if spec.b("captions") {
                " · 自动字幕"
            } else {
                ""
            }
        );
        let mut scope = vec![if max > 0 {
            format!("缺镜头时从 B 站额外下载最多 {max} 条")
        } else {
            "不自动补充下载".into()
        }];
        if a.b("mustUseAll") {
            scope.push("所有指定原片和作品都必须入片".into());
        }
        if !spec.arr("queries").is_empty() {
            scope.push(
                spec.arr("queries")
                    .iter()
                    .filter_map(V::as_str)
                    .collect::<Vec<_>>()
                    .join(" → "),
            );
        }
        if !self.project.is_empty() {
            scope.push("范围 · 仅本项目".into());
        }
        if !spec.s("title").is_empty() {
            scope.push(format!("标题 · {}", spec.s("title")));
        }
        for (k, name) in ids.iter().zip(titles) {
            let role = if *k == spec["firstAsset"] {
                "开头必用"
            } else if spec.arr("requiredIds").contains(k) {
                "必用"
            } else {
                "本地候选"
            };
            scope.push(format!("{role} · {}", name.as_str().unwrap_or("")));
        }
        for link in &links {
            scope.push(format!("下载 · {link}"));
        }
        self.approve(t,"produce",json!({"action":if direct{"确认制作并导出"}else{"确认制作审片"},"category":category,"links":scope,"titles":[]}))?;
        self.check_project(&ids)?;
        let result = e.create(&spec, Some(self.session))?;
        t.submitted |= downloads;
        merge(
            item,
            json!({"text":format!("已提交制作「{}」 · {}",spec.s("name"),if direct{"完成后导出"}else{"完成后审片"}),"production":result["id"]}),
        );
        Ok(
            json!({"id":result["id"],"state":result["state"],"submitted":true,"delivery":spec["delivery"]}),
        )
    }
    fn manage(&self, t: &mut Turn, name: &str, a: &V, item: &mut V) -> Result<V> {
        let e = self.e;
        let k = if let Some(v) = a["id"].as_str() {
            v.to_string()
        } else {
            lock(&e.agent.dialog)
                .messages
                .iter()
                .rev()
                .find_map(|v| v["production"].as_str())
                .context("当前会话还没有制作任务")?
                .to_string()
        };
        let p = e.detail(&k)?;
        ensure!(
            p["session"] == self.session && p["spec"].s("project") == self.project,
            "不能操作其他会话或项目的任务"
        );
        let title = p["spec"].s("name");
        if name == "production_status" {
            merge(
                item,
                json!({"production":k,"text":format!("{title} · {} · {}%",p.s("state"),p["progress"])}),
            );
            return Ok(describe(&p));
        }
        let action = a.s("action");
        let (pattern, label) = match action {
            "supplement" => ("补充|加入|添加|新增|增加|补入|supplement", "补充本地备选"),
            "pause" => ("暂停|pause", "暂停制作"),
            "resume" => ("继续|恢复|resume", "继续制作"),
            "retry" => ("重试|再试|retry", "重试制作"),
            "cancel" => ("取消|停止|终止|cancel|stop", "取消制作"),
            "approve" => ("导出|交付|export", "导出成片"),
            "refresh" => ("刷新|重新(生成)?审片|更新预览|refresh", "刷新审片"),
            "replace" => ("替换|换成|换掉|更换|换为|换一个|replace", "替换镜头"),
            "lock" => (r"锁定|锁住|保留|\block\b", "锁定镜头"),
            "unlock" => ("解锁|解除锁定|unlock", "解锁镜头"),
            _ => bail!("未知制作操作"),
        };
        ensure!(
            requested(&t.user, pattern) && !(action == "lock" && has(&t.user, "解除锁定")),
            "需要明确指定本次制作操作"
        );
        ensure!(
            action == "supplement" || a["localNumbers"].is_null(),
            "只有补充备选可以指定本地素材"
        );
        let mut req = json!({"id":k,"action":action});
        let revision = if action == "refresh" {
            &p["currentRevision"]
        } else {
            &p["revision"]
        };
        let mut summary = vec![format!(
            "当前状态 · {} · {} 秒 · {}",
            p.s("state"),
            p["spec"]["seconds"],
            p["spec"].s("ratio")
        )];
        if name == "edit_video" || matches!(action, "approve" | "refresh" | "supplement") {
            ensure!(
                revision.is_i64() && (a["revision"].is_null() || a["revision"] == *revision),
                "版本已更新，请核对工程"
            );
            req["revision"] = revision.clone();
            summary.push(format!("工程版本 {revision}"));
        }
        if action == "supplement" {
            ensure!(
                p["state"] == "review" && p["revision"] == p["currentRevision"],
                "请在最新审片就绪后添加备选"
            );
            ensure!(
                local(&t.user) || prior(&t.user),
                "请明确指定上一次本地素材列表的序号"
            );
            let candidates = selected(a.arr("localNumbers"), &t.local)?;
            ensure!(!candidates.is_empty(), "请指明要加入备选的本地素材序号");
            let mut ids = vec![];
            for v in candidates {
                let k = id(v.s("local"))?;
                ensure!(
                    !p.arr("sources").iter().any(|s| s["asset"] == k),
                    "素材已在本次制作范围内"
                );
                let row = e.asset(k)?;
                ensure!(row.n("width", 0) > 0, "补充素材需要有画面");
                ids.push(row["id"].clone());
                summary.push(format!("新增备选 · {}", row.s("title")));
            }
            self.check_project(&ids)?;
            summary.push("只分析以上素材，保留原审片和锁定镜头，不联网补采".into());
            req["ids"] = json!(ids);
        } else if name == "edit_video" {
            let n = a.n("number", 0);
            ensure!(n > 0, "需要指定镜头序号");
            let d = p
                .arr("decisions")
                .get(n as usize - 1)
                .context("镜头序号无效")?;
            ensure!(
                p["state"] == "review" && p["revision"] == p["currentRevision"],
                "请先核对最新审片版本"
            );
            req["clip"] = d["clip"].clone();
            summary.push(format!(
                "第 {n} 段 · {} · {}",
                d["chosen"].s("title"),
                d["chosen"].s("label")
            ));
            if action == "replace" {
                let choice = if !a.s("query").is_empty() {
                    let _slot = e.jobs.enter(Lane::Analyze, self.c)?;
                    let mut exclude = p["spec"].arr("exclude").to_vec();
                    exclude.extend(
                        p.arr("decisions")
                            .iter()
                            .map(|d| d["chosen"]["id"].clone())
                            .filter(V::is_string),
                    );
                    let ids = p
                        .arr("sources")
                        .iter()
                        .filter(|v| crate::workflow::ok(&v["analysis"]))
                        .map(|v| &v["asset"])
                        .collect::<Vec<_>>();
                    let hits=e.find(&[a.s("query").into()],&json!({"clean":true,"unique":true,"minDuration":d["length"],"ids":ids,"exclude":exclude}),self.c)?.remove(0);
                    hits.into_iter()
                        .find(|v| !v.s("hash").is_empty() && v["id"].is_string())
                        .context(
                            "本次素材没有合适的替换镜头。可先授权查询本地素材，再确认补充备选",
                        )?
                } else {
                    d.arr("alternatives")
                        .get(a.n("alternative", 1) as usize - 1)
                        .context("没有这个备选镜头")?
                        .clone()
                };
                req["shot"] = choice["id"].clone();
                summary.push(format!(
                    "换成 · {} · {}",
                    choice.s("title"),
                    choice.s("label")
                ));
            }
        } else {
            if p["spec"].n("maxDownloads", 0) > 0 {
                summary.push(format!("补充上限 {} 条", p["spec"]["maxDownloads"]));
            }
            if p["spec"]["delivery"] == "export" {
                summary.push("完成后直接导出".into());
            }
        }
        self.approve(
            t,
            &format!("{k}-{action}"),
            json!({"action":label,"category":title,"links":summary,"titles":[]}),
        )?;
        if action == "supplement" {
            self.check_project(req.arr("ids"))?;
        }
        let result = if name == "edit_video" {
            e.edit_video(&req)?
        } else {
            e.control(&req)?
        };
        merge(
            item,
            json!({"production":k,"text":format!("已提交{label} · {title}")}),
        );
        Ok(json!({"id":k,"state":result["state"],"revision":result["revision"],"action":action}))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_expansion() {
        let shape = &tools()
            .iter()
            .find(|x| x["name"] == "create_video")
            .unwrap()["parameters"];
        assert!(fits(
            shape,
            &json!({"firstLocalNumber":1,"localLimit":1,"count":1,"delivery":"review"})
        ));
        for v in [
            json!({"session":"x"}),
            json!({"approve":true}),
            json!({"maxDownloads":13}),
            json!({"delivery":"save"}),
            json!({"ids":["x"]}),
            json!({"numbers":[0]}),
        ] {
            assert!(!fits(shape, &v));
        }
    }
}
