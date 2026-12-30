//! Persistent production ledger. Every side effect is preceded by a recorded
//! attempt. The runner holds no database lock during network, decoding or AI.
use crate::{
    common::*,
    planning,
    task::{underway, Lane},
};
use std::{collections::HashSet, thread};
fn strings_of(v: &V, k: &str, n: usize, length: usize, unique: bool) -> Result<Vec<String>> {
    ensure!(
        v.get(k).is_none_or(V::is_array) && v.arr(k).len() <= n,
        "{k} 数量或格式无效"
    );
    let mut values = vec![];
    for value in v.arr(k) {
        let val = text(value.as_str().context("列表项应为文字")?, length)?.to_string();
        if !unique || !values.contains(&val) {
            values.push(val)
        }
    }
    Ok(values)
}
pub fn ok(step: &V) -> bool {
    matches!(step.s("state"), "done" | "existing")
}
pub fn summarize(p: &V) -> V {
    let spec = &p["spec"];
    let src = p.arr("sources");
    let mut out = fields(
        p,
        &[
            "id", "state", "phase", "progress", "created", "updated", "film", "revision",
            "duration", "error", "attempts",
        ],
    );
    let ready = src.iter().filter(|v| ok(&v["analysis"])).count();
    let failed = src
        .iter()
        .filter(|v| v["analysis"]["state"] == "error" || v["download"]["state"] == "error")
        .count();
    merge(
        &mut out,
        json!({"name":spec["name"],"count":src.len(),"ready":ready,"failed":failed,
  "target":(spec.f("seconds",0.)*1000.).round()as i64,"ratio":spec["ratio"],"previewId":p["preview"]["id"],
  "outputId":p["output"]["id"],"spent":src.iter().filter(|s|s["kind"]=="fill"&&!s.b("reusedLocal")).count(),"budget":spec["maxDownloads"]}),
    );
    out
}
pub fn clear(v: &mut V, keys: &[&str]) {
    if let Some(o) = v.as_object_mut() {
        for k in keys {
            o.remove(*k);
        }
    }
}
pub fn local(e: &Engine, k: &str) -> Result<V> {
    let a = e.asset(k)?;
    ensure!(
        a.n("width", 0) > 0 && !a.b("hashMismatch"),
        "只有有画面且有效的素材可以参与制作"
    );
    e.live(&a)?;
    Ok(
        json!({"kind":"local","asset":k,"title":a["title"],"sha":a["sha"],"analysis":{"attempts":0}}),
    )
}
fn allowed(p: &V) -> V {
    let v = &p["spec"];
    json!({"workspace":p["workspace"],"session":p["session"],"ids":v["ids"],"requiredIds":v["requiredIds"],"firstAsset":v["firstAsset"],
  "links":v["links"],"queries":v["queries"],"site":if v.n("maxDownloads",0)>0{"B站"}else{""},"limit":v["maxDownloads"],
  "delivery":v["delivery"],"exclude":v["exclude"],"project":v["project"],"requiredLinks":v["requiredLinks"]})
}
pub fn fix_authority(p: &mut V) {
    p["authorization"] = allowed(p);
}
fn save_row(e: &Engine, p: &V) -> Result<()> {
    e.verify()?;
    let summary = summarize(p);
    let mut db = lock(&e.db);
    let tx = db.transaction()?;
    tx.execute("INSERT INTO productions(id,updated,session,state,summary,data) VALUES(?,?,?,?,?,?)
  ON CONFLICT(id) DO UPDATE SET state=excluded.state,summary=excluded.summary,data=excluded.data,updated=excluded.updated",
   params![p.s("id"),p.n("updated",0),p["session"].as_str(),p.s("state"),summary.to_string(),p.to_string()])?;
    crate::server::receipt(&tx, &summary)?;
    tx.commit()?;
    e.notify("production", summary);
    Ok(())
}
pub enum Step {
    Analyze(usize),
    Download(usize),
    Preview,
    Export,
}
impl Step {
    fn entry<'a>(&self, p: &'a mut V) -> &'a mut V {
        match self {
            Self::Analyze(n) => &mut p["sources"][*n]["analysis"],
            Self::Download(n) => &mut p["sources"][*n]["download"],
            Self::Preview => &mut p["previewStep"],
            Self::Export => &mut p["exportStep"],
        }
    }
    fn name(&self) -> (&'static str, &'static str, Lane) {
        match self {
            Self::Analyze(_) => ("analysis", "分析素材", Lane::Analyze),
            Self::Download(_) => ("download", "获取素材", Lane::Network),
            Self::Preview => ("render", "生成审片", Lane::Preview),
            Self::Export => ("render", "合成成片", Lane::Encode),
        }
    }
}
impl Engine {
    pub fn brief(&self, a: &V) -> Result<V> {
        let name = text(a.name("name", "新视频"), 80)?;
        let queries = strings_of(a, "queries", 32, 160, false)?;
        let count = a.range(
            "count",
            8.max(queries.len() as i64),
            1.max(queries.len() as i64),
            100,
        )?;
        let ratio = a.name("ratio", "9:16");
        crate::analysis::format_size(ratio)?;
        let seconds = a.f("seconds", 30.);
        ensure!(
            (0.5..=3600.).contains(&seconds) && seconds * 1000. >= count as f64 * 120.,
            "请检查时长与分镜数量"
        );
        ensure!(
            a.get("title").is_none_or(V::is_string)
                && a.s("title").chars().count() <= 240
                && !a.s("title").contains('\0'),
            "标题无效"
        );
        let links = strings_of(a, "links", 30, 2048, true)?;
        let valid = regex::Regex::new(r"^(https?://[^\s]+|BV[a-zA-Z0-9]{10}(?::[1-9]\d{0,4})?)$")?;
        ensure!(
            links.iter().all(|s| valid.is_match(s)),
            "请使用作品页面链接或 BV 编号"
        );
        let max = a.range("maxDownloads", 0, 0, 12)?;
        ensure!(max == 0 || !queries.is_empty(), "缺口补充需要分镜关键词");
        let limit = a.range("localLimit", 10, 0, 100)? as usize;
        let project = a.s("project");
        self.project_exists(project)?;
        let ids = if a.get("ids").is_some() {
            strings_of(a, "ids", 150, 32, true)?
        } else if !links.is_empty() && a.get("localLimit").is_none() {
            vec![]
        } else {
            self.available_assets(&fields(a, &["project"]), true, 0, limit)?
                .iter()
                .map(|v| v.s("id").to_string())
                .collect()
        };
        ensure!(
            !ids.is_empty() || !links.is_empty() || max > 0,
            "没有可用画面，请先导入素材、添加作品页或允许补充"
        );
        let exclude = strings_of(a, "exclude", 500, 32, true)?;
        for key in ids.iter().chain(&exclude) {
            id(key)?;
        }
        let mut required = if a.b("mustUseAll") {
            ids.clone()
        } else {
            strings_of(a, "requiredIds", 150, 32, true)?
        };
        let required_links = if a.b("mustUseAll") {
            links.clone()
        } else {
            strings_of(a, "requiredLinks", 30, 2048, true)?
        };
        if let Some(first) = a["firstAsset"].as_str().filter(|s| !s.is_empty()) {
            id(first)?;
            required.retain(|v| v != first);
            required.insert(0, first.to_string());
        }
        ensure!(
            required.iter().all(|k| ids.contains(k))
                && required_links.iter().all(|k| links.contains(k)),
            "必用原片或指定作品不在本次允许的范围，不能替换"
        );
        ensure!(
            (required.len() + required_links.len()) as i64 <= count,
            "必用素材多于镜头数，请调整镜头数"
        );
        let delivery = a.name("delivery", "review");
        let device = a.name("device", "auto");
        let resolution = a.range("resolution", 1080, 540, 2160)?;
        ensure!(
            matches!(delivery, "review" | "export")
                && matches!(device, "cpu" | "nvenc" | "auto")
                && matches!(resolution, 540 | 720 | 1080 | 2160),
            "输出设置无效"
        );
        for key in [
            "vision",
            "captions",
            "fade",
            "silent",
            "allowShort",
            "avoidUsed",
            "mustUseAll",
        ] {
            ensure!(a.get(key).is_none_or(V::is_boolean), "制作开关格式无效");
        }
        for key in ["threshold", "seconds", "minQuality"] {
            ensure!(a.get(key).is_none_or(V::is_number), "制作数值格式无效");
        }
        let preference = a.name("preference", "balanced");
        ensure!(
            matches!(preference, "balanced" | "quality" | "long"),
            "选片偏好无效"
        );
        let threshold = a.f("threshold", 30.);
        let quality = a.f("minQuality", 0.);
        ensure!(
            (3.0..=95.).contains(&threshold) && (0.0..=1.).contains(&quality),
            "切镜阈值或质量分无效"
        );
        let mut spec = json!({"name":name,"queries":queries,"count":count,"ratio":ratio,"seconds":seconds,
   "title":a.s("title"),"links":links,"maxDownloads":max,"ids":ids,"exclude":exclude,"delivery":delivery,"resolution":resolution,
   "device":device,"vision":a["vision"].as_bool().unwrap_or(!queries.is_empty()),"captions":a.b("captions"),"fade":a.b("fade"),
   "silent":a.b("silent"),"avoidUsed":a.b("avoidUsed"),"allowShort":a.b("allowShort"),"threshold":threshold,"minQuality":quality,
   "requiredIds":required,"requiredLinks":required_links,"language":text(a.name("language","自动"),32)?});
        if preference != "balanced" {
            spec["preference"] = json!(preference);
        }
        if !project.is_empty() {
            spec["project"] = json!(project);
        }
        if !a.s("firstAsset").is_empty() {
            spec["firstAsset"] = a["firstAsset"].clone();
        }
        Ok(spec)
    }
    pub fn production(&self, k: &str) -> Result<V> {
        id(k)?;
        if let Some(p) = lock(&self.flow_changes).get(k) {
            return Ok(p.clone());
        }
        let data = self.one("SELECT data FROM productions WHERE id=?", [k])?;
        ensure!(
            data["schema"] == 1 && data["id"] == k,
            "制作任务记录格式错误"
        );
        Ok(data)
    }
    pub fn productions(&self, a: &V, session: Option<&str>) -> Result<V> {
        let n = a.range("limit", 30, 1, 200)?;
        let offset = a.range("offset", 0, 0, 10_000_000)?;
        let project = a["project"].as_str();
        let film = a["film"].as_str().map(id).transpose()?;
        if let Some(p) = project.filter(|p| !p.is_empty()) {
            id(p)?;
        }
        Ok(V::Array(self.list(
            "SELECT summary FROM productions WHERE (?1 IS NULL OR session=?1)
            AND (?4 IS NULL OR coalesce(json_extract(data,'$.spec.project'),'')=?4)
            AND (?5 IS NULL OR json_extract(summary,'$.film')=?5)
            ORDER BY updated DESC,rowid DESC LIMIT ?2 OFFSET ?3",
            params![session, n, offset, project, film],
        )?))
    }
    pub fn detail(&self, k: &str) -> Result<V> {
        let mut p = self.production(k)?;
        let active = if underway(p.s("state")) {
            self.list("SELECT data FROM jobs WHERE json_extract(data,'$.workflow')=? AND json_extract(data,'$.state') IN ('running','queued')",[k])?
        } else {
            vec![]
        };
        let selected = p
            .arr("decisions")
            .iter()
            .map(|v| v["chosen"].s("id").to_owned())
            .collect::<HashSet<_>>();
        let cards = if p["spec"].b("avoidUsed") {
            Some(self.film_cards()?)
        } else {
            None
        };
        let film = p.s("film").to_owned();
        if let Some(rows) = p["decisions"].as_array_mut() {
            for d in rows {
                if let Some(list) = d["alternatives"].as_array_mut() {
                    list.retain(|h| !selected.contains(h.s("id")));
                    if let Some(cards) = &cards {
                        for h in list.iter_mut() {
                            let refs = crate::review::references(cards, &film, h.s("asset"));
                            if !refs.is_null() {
                                merge(h, refs);
                            }
                        }
                        list.sort_by_key(|h| h["reuseKey"].is_string());
                    }
                }
            }
        }
        if let Some(f) = p["film"].as_str() {
            let rev = lock(&self.db)
                .query_row("SELECT revision FROM film_catalog WHERE id=?", [f], |r| {
                    r.get::<_, i64>(0)
                })
                .optional()?;
            p["currentRevision"] = json!(rev);
            if p["currentRevision"] == p["revision"]
                && p["preview"]["id"].is_string()
                && !p["preview"]["visibility"].is_object()
            {
                if let Ok(current) = self.film(&film) {
                    if planning::digest(&current).is_ok_and(|hash| p["digest"] == hash) {
                        crate::review::legacy(&mut p, &current);
                    }
                }
            }
        }
        p["active"] = json!(active);
        for (slot, field, key) in [
            ("preview", "previewPath", "relative"),
            ("output", "outputPath", "relative"),
            ("output", "manifestPath", "manifest"),
        ] {
            if let Some(relative) = p[slot][key].as_str() {
                ensure!(relative.starts_with("exports/"), "交付记录不合法");
                p[field] = json!(self.path(relative)?);
            }
        }
        Ok(p)
    }
    pub fn save_flow(&self, p: &mut V) -> Result<()> {
        p["updated"] = json!(now());
        save_row(self, p)
    }
    pub fn flush_productions(&self) -> Result<()> {
        let mut m = lock(&self.flow_changes);
        for key in m.keys().cloned().collect::<Vec<_>>() {
            save_row(self, &m[&key])?;
            m.remove(&key);
        }
        Ok(())
    }
    pub fn phase(&self, p: &mut V, phase: &str, progress: i64, c: &Cancel) -> Result<()> {
        c.check()?;
        p["phase"] = json!(phase);
        p["progress"] = json!(progress);
        self.save_flow(p)
    }
    pub fn step(
        &self,
        p: &mut V,
        step: Step,
        c: &Cancel,
        work: impl FnOnce(&mut V) -> Result<V>,
    ) -> Result<V> {
        c.check()?;
        let k = uid();
        let (kind, name, lane) = step.name();
        let mut job = json!({"id":k,"workflow":p["id"],"batch":p["id"],"session":p["session"],"kind":kind,"name":name,
   "created":now(),"state":"queued","stage":"正在排队","progress":0});
        let item = step.entry(p);
        *item = json!({"attempts":item.n("attempts",0)+1,"job":k,"state":"queued"});
        self.verify()?;
        lock(&self.db).execute(
            "INSERT INTO jobs(id,created,data,input) VALUES(?,?,?,'{}')",
            params![k, job.n("created", 0), job.to_string()],
        )?;
        self.save_flow(p)?;
        let done = (|| -> Result<V> {
            let _slot = self.jobs.enter(lane, c)?;
            c.check()?;
            merge(&mut job, json!({"state":"running","stage":name}));
            self.write_job(&job)?;
            step.entry(p)["state"] = json!("running");
            self.save_flow(p)?;
            if matches!(step, Step::Analyze(_)) {
                interrupt_at("analysis");
            }
            work(p)
        })();
        match &done {
            Ok(extra) => {
                merge(
                    &mut job,
                    json!({"state":"done","stage":"完成","progress":100}),
                );
                merge(
                    &mut job,
                    fields(
                        extra,
                        &[
                            "asset", "path", "name", "state", "stage", "message", "reused", "film",
                            "stats",
                        ],
                    ),
                );
                merge(
                    step.entry(p),
                    json!({"state":job["state"],"message":job["message"],"reused":job.b("reused")||job["state"]=="existing"}),
                );
            }
            Err(e) => {
                let state = if c.reason() == 2 {
                    "cancelled"
                } else if c.reason() > 0 {
                    "interrupted"
                } else {
                    "error"
                };
                merge(
                    &mut job,
                    json!({"state":state,"message":format!("{e:#}"),"stage":"未完成"}),
                );
                merge(step.entry(p), fields(&job, &["state", "message"]));
            }
        }
        if let Err(e) = self.write_job(&job) {
            lock(&self.changes).insert(k, job);
            return Err(e);
        }
        self.save_flow(p)?;
        done
    }
    pub fn create(self: &Arc<Self>, input: &V, session: Option<&str>) -> Result<V> {
        let _guard = lock(&self.controls);
        let spec = self.brief(input)?;
        ensure!(
            spec.n("maxDownloads", 0) == 0 || self.runtime.bili(),
            "补充作品需要先启用 B 站"
        );
        let mut sources = vec![];
        for k in spec.arr("ids") {
            sources.push(local(self, k.as_str().unwrap())?);
        }
        for link in spec.arr("links") {
            sources.push(json!({"kind":"link","link":link,"analysis":{"attempts":0}}));
        }
        if spec.b("vision") && !self.runtime.available("vision") {
            ensure!(
                spec.n("maxDownloads", 0) == 0
                    && !sources.is_empty()
                    && sources
                        .iter()
                        .all(|s| self.insight(s.s("asset")).is_ok_and(|v| v.b("vision"))),
                "需要安装中文图文组件，或关闭画面理解"
            );
        }
        if spec.b("captions") && !self.runtime.available("voice") {
            ensure!(
                spec.n("maxDownloads", 0) == 0
                    && sources
                        .iter()
                        .all(|s| self.asset(s.s("asset")).is_ok_and(|a| !a.b("audio"))
                            || self.insight(s.s("asset")).is_ok_and(|v| v.b("voice"))),
                "需要安装语音识别组件，或关闭自动字幕"
            );
        }
        ensure!(free(&self.root) > 32 * 1048576, "请先释放工作区磁盘空间");
        let mut p = json!({"schema":1,"id":uid(),"session":session,"workspace":self.key,"created":now(),"updated":now(),"spec":spec,
   "state":"queued","phase":"collect","progress":0,"sources":sources,"notes":[],"gaps":[],"decisions":[],"previewStep":{"attempts":0},
   "exportStep":{"attempts":0},"attempts":0,"changes":[],"captionReview":[]});
        fix_authority(&mut p);
        self.launch(p)
    }
    fn launch(self: &Arc<Self>, mut p: V) -> Result<V> {
        let k = id(p.s("id"))?.to_string();
        ensure!(
            !self.stopping.load(Ordering::Acquire) && !self.jobs.maintenance(),
            "当前无法提交制作任务"
        );
        let mut active = lock(&self.sessions);
        ensure!(
            !active.contains_key(&k) && active.len() < 80,
            "请等待当前操作结束"
        );
        p["state"] = json!("queued");
        clear(&mut p, &["error"]);
        p["attempts"] = json!(p.n("attempts", 0) + 1);
        self.save_flow(&mut p)?;
        let summary = summarize(&p);
        let c = Cancel::new();
        active.insert(k.clone(), c.clone());
        drop(active);
        let e = self.clone();
        let key = k.clone();
        if let Err(err) = thread::Builder::new()
            .name(format!("make-{}", &k[..8]))
            .spawn(move || {
                let result =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<()> {
                        c.check()?;
                        p["state"] = json!("running");
                        e.save_flow(&mut p)?;
                        e.pipeline(&mut p, &c)
                    }))
                    .unwrap_or_else(|_| Err(anyhow!("制作步骤异常中断，请检查后重试")));
                if p["state"] != "done" {
                    if c.reason() != 0 {
                        p["state"] = json!(match c.reason() {
                            1 => "paused",
                            2 => "cancelled",
                            _ => "interrupted",
                        });
                    } else if let Err(err) = result {
                        p["state"] = json!("failed");
                        p["error"] = json!(format!("{err:#}"));
                    }
                }
                {
                    let _guard = lock(&e.controls);
                    if let Err(error) = e.save_flow(&mut p) {
                        lock(&e.flow_changes).insert(key.clone(), p);
                        e.notify("warning", json!(error.to_string()));
                    }
                    lock(&e.sessions).remove(&key);
                }
                e.refresh();
            })
        {
            lock(&self.sessions).remove(&k);
            let mut p = self.production(&k)?;
            p["state"] = json!("failed");
            p["error"] = json!(err.to_string());
            self.save_flow(&mut p)?;
            bail!("制作线程启动失败");
        }
        Ok(summary)
    }
    fn validate_production(&self, p: &V) -> Result<()> {
        let spec = self.brief(&p["spec"])?;
        ensure!(
            p["workspace"].is_null() || p["workspace"] == self.key,
            "制作对应的工作区已经切换"
        );
        ensure!(
            p["authorization"].is_null() || allowed(p) == p["authorization"],
            "本次制作授权范围已变化，请重新提交"
        );
        let fill = p
            .arr("sources")
            .iter()
            .filter(|v| v["kind"] == "fill" && !v.b("reusedLocal"))
            .count();
        ensure!(
            fill <= spec.n("maxDownloads", 0) as usize && p.arr("sources").len() <= 220,
            "采集数量超限"
        );
        let matcher = regex::Regex::new(r"^BV[a-zA-Z0-9]{10}(:[1-9]\d{0,4})?$")?;
        for s in p.arr("sources") {
            if let Some(k) = s["asset"].as_str() {
                id(k)?;
            }
            match s.s("kind") {
                "local" => ensure!(spec.arr("ids").contains(&s["asset"]), "本地素材范围已变化"),
                "link" => ensure!(spec.arr("links").contains(&s["link"]), "指定作品范围已变化"),
                "fill" => ensure!(
                    matcher.is_match(s.s("link")) && spec.arr("queries").contains(&s["query"]),
                    "补充作品未获授权"
                ),
                _ => bail!("素材来源无效"),
            }
        }
        Ok(())
    }
    pub fn control(self: &Arc<Self>, a: &V) -> Result<V> {
        let _guard = lock(&self.controls);
        let k = id(a.s("id"))?;
        let mut p = self.production(k)?;
        ensure!(
            !p.b("archivedSource"),
            "旧版任务已归档，请打开对应工程或新建制作"
        );
        let action = a.s("action");
        let handle = lock(&self.sessions).get(k).cloned();
        if matches!(action, "pause" | "cancel") {
            if let Some(c) = handle {
                c.stop(if action == "pause" { 1 } else { 2 });
                p["state"] = json!("pausing");
                return Ok(summarize(&p));
            }
            ensure!(
                action == "cancel" && !matches!(p.s("state"), "done" | "cancelled"),
                "当前任务无法暂停或取消"
            );
            p["state"] = json!("cancelled");
            self.save_flow(&mut p)?;
            return Ok(summarize(&p));
        }
        ensure!(
            handle.is_none() && !underway(p.s("state")),
            "请等待当前步骤结束"
        );
        self.validate_production(&p)?;
        match action {
            "resume" | "retry" => ensure!(
                matches!(p.s("state"), "failed" | "paused" | "interrupted"),
                "当前任务无需继续"
            ),
            "approve" => {
                ensure!(
                    !p.arr("decisions").iter().any(|d| d["feedback"] == "reject"),
                    "还有标记为待替换的镜头，请先替换、接受或撤销评价"
                );
                ensure!(
                    p["state"] == "review"
                        && p["preview"]["revision"] == a["revision"]
                        && p["preview"]["id"].is_string(),
                    "请先生成并确认这一版审片"
                );
                let f = self.reviewed(&p, a.n("revision", 0))?;
                let path = self.file(p["preview"].s("id"), "file", None)?;
                ensure!(
                    hash_file(&path)? == p["preview"].s("hash"),
                    "审片内容已变化，不能交付"
                );
                p["approved"] = f["revision"].clone();
                p["approval"] = json!({"revision":f["revision"],"digest":p["digest"],"preview":p["preview"]["hash"],"at":now(),"workspace":self.key,"reuse":a.b("reuse")});
            }
            "refresh" => {
                ensure!(
                    matches!(p.s("state"), "failed" | "review" | "paused" | "interrupted")
                        && p["film"].is_string(),
                    "暂无工程可刷新"
                );
                let f = self.film(p.s("film"))?;
                ensure!(f["revision"] == a["revision"], "当前工程版本已变化");
                self.sync_film(&mut p, &f)?;
                clear(&mut p, &["approved", "approval"]);
                p["spec"]["delivery"] = json!("review");
                fix_authority(&mut p);
            }
            "supplement" if p["film"].is_string() => {
                // Explicitly extend the approved list. The reviewed timeline, preview and
                // download quota stay intact. A separate reviewed edit changes the cut.
                ensure!(
                    p["state"] == "review" && p["pendingFilm"].is_null(),
                    "请在审片就绪后补充备选"
                );
                self.reviewed(&p, a.range("revision", -1, 1, i64::MAX)?)?;
                let mut added = vec![];
                for k in strings_of(a, "ids", 100, 32, true)? {
                    if !p.arr("sources").iter().any(|v| v["asset"] == k) {
                        p["sources"].as_array_mut().unwrap().push(local(self, &k)?);
                        p["spec"]["ids"].as_array_mut().unwrap().push(json!(k));
                        added.push(k);
                    }
                }
                ensure!(
                    !added.is_empty()
                        && p["spec"].arr("ids").len() <= 150
                        && p.arr("sources").len() <= 220,
                    "没有新素材或总数超限"
                );
                clear(&mut p, &["approved", "approval"]);
                p["pendingCandidates"] = json!(added);
                p["spec"]["delivery"] = json!("review");
                fix_authority(&mut p);
            }
            "supplement" | "accept_short" => {
                ensure!(
                    p["film"].is_null()
                        && p["pendingFilm"].is_null()
                        && matches!(p.s("state"), "failed" | "paused" | "interrupted"),
                    "只可在生成工程前补充素材或接受短版"
                );
                if action == "accept_short" {
                    p["spec"]["allowShort"] = json!(true);
                } else {
                    let before = p.arr("sources").len();
                    for k in strings_of(a, "ids", 100, 32, true)? {
                        if !p.arr("sources").iter().any(|v| v["asset"] == k) {
                            p["sources"].as_array_mut().unwrap().push(local(self, &k)?);
                            p["spec"]["ids"].as_array_mut().unwrap().push(json!(k));
                        }
                    }
                    ensure!(
                        p.arr("sources").len() > before && p["spec"].arr("ids").len() <= 150,
                        "没有新素材或总数超限"
                    );
                }
                fix_authority(&mut p);
            }
            _ => bail!("制作操作无效"),
        }
        self.launch(p)
    }
    pub fn edit_video(self: &Arc<Self>, a: &V) -> Result<V> {
        let _guard = lock(&self.controls);
        let mut p = self.production(a.s("id"))?;
        ensure!(
            !lock(&self.sessions).contains_key(a.s("id")) && p["state"] == "review",
            "请先等待审片完成"
        );
        self.validate_production(&p)?;
        if self.apply_edit(&mut p, a)? {
            clear(&mut p, &["approved", "approval"]);
            p["spec"]["delivery"] = json!("review");
            fix_authority(&mut p);
            self.launch(p)
        } else {
            self.save_flow(&mut p)?;
            Ok(summarize(&p))
        }
    }
    fn collect_source(&self, p: &mut V, n: usize, c: &Cancel) -> Result<()> {
        c.check()?;
        let spec = p["spec"].clone();
        if !p["sources"][n]["asset"].is_string() {
            let link = p["sources"][n].field("link")?.to_string();
            if p["sources"][n]["kind"] == "fill" {
                ensure!(self.runtime.bili(), "B 站组件未启用，无法补充");
            }
            let result=self.step(p,Step::Download(n),c,|_|{
    self.download(&json!({"link":link,"project":spec["project"],"category":spec["name"],"noComments":true}),c)
   });
            match result {
                Ok(job) => p["sources"][n]["asset"] = job["asset"].clone(),
                Err(e) => {
                    c.check()?;
                    if e.to_string().contains("限流") {
                        p["limited"] = json!(true);
                    }
                    return Ok(());
                }
            }
        }
        let k = p["sources"][n].s("asset").to_owned();
        if p["sources"][n].b("reusedLocal") && !spec.s("project").is_empty() {
            let a = self.asset(&k)?;
            self.verified(&a, c)?;
            crate::catalog::link(&lock(&self.db), spec.s("project"), &k)?;
        }
        let data = self.asset(&k);
        let mut failed = None;
        match data {
            Ok(a)
                if a.n("width", 0) > 0
                    && (p["sources"][n]["sha"].is_null() || p["sources"][n]["sha"] == a["sha"]) =>
            {
                p["sources"][n]["sha"] = a["sha"].clone();
                p["sources"][n]["title"] = a["title"].clone();
                if ok(&p["sources"][n]["analysis"])
                    && self.insight(&k).is_ok_and(|d| {
                        d["sha"] == a["sha"]
                            && (!spec.b("vision") || d.b("vision"))
                            && (!spec.b("captions") || !a.b("audio") || d.b("voice"))
                    })
                {
                    self.verified(&a, c)?;
                    p["sources"][n]["analysis"]["reused"] = json!(true);
                } else {
                    let input = json!({"sha":a["sha"],"threshold":spec["threshold"],"vision":spec["vision"],"voice":spec["captions"]});
                    if let Err(e) =
                        self.step(p, Step::Analyze(n), c, |_| self.analyze(&k, &input, c))
                    {
                        c.check()?;
                        failed = Some(format!("{e:#}"));
                    }
                }
            }
            _ => failed = Some("素材已移出、没有画面或版本不同".into()),
        }
        if let Some(error) = failed {
            merge(
                &mut p["sources"][n]["analysis"],
                json!({"state":"error","message":error}),
            );
        }
        let complete = p
            .arr("sources")
            .iter()
            .filter(|v| ok(&v["analysis"]))
            .count();
        p["progress"] = json!(5 + 40 * complete / p.arr("sources").len().max(1));
        self.save_flow(p)
    }
    fn draft(&self, p: &mut V, c: &Cancel) -> Result<()> {
        clear(p, &["limited"]);
        self.phase(p, "analyze", 4, c)?;
        for n in 0..p.arr("sources").len() {
            if p["sources"][n]["asset"].is_null() {
                if p.b("limited") {
                    continue;
                }
                self.phase(p, "collect", p.n("progress", 5), c)?;
            }
            self.collect_source(p, n, c)?;
        }
        self.phase(p, "select", 50, c)?;
        let mut selected = planning::choose(self, p, c)?;
        let mut tried = HashSet::new();
        while !p.b("limited") && !p.arr("gaps").is_empty() {
            let spent = p
                .arr("sources")
                .iter()
                .filter(|s| s["kind"] == "fill" && !s.b("reusedLocal"))
                .count() as i64;
            let remaining = p["spec"].n("maxDownloads", 0) - spent;
            if remaining <= 0 {
                break;
            }
            let Some(q) = p
                .arr("gaps")
                .iter()
                .filter_map(V::as_str)
                .find(|q| p["spec"].arr("queries").iter().any(|v| v == q) && !tried.contains(*q))
                .map(str::to_string)
            else {
                break;
            };
            tried.insert(q.clone());
            self.phase(p, "collect", 50, c)?;
            let listing = {
                let _permit = self.jobs.enter(Lane::Network, c)?;
                match self.query(&json!({"kind":"keyword","query":q,"order":"relevance","limit":(remaining+6).min(20)}),c){
     Ok(result)=>result,
     Err(err)=>{if err.to_string().contains("限流"){p["limited"]=json!(true);}return Err(err)}
    }
            };
            let mut found = None;
            for item in listing.as_array().context("未得到有效补充候选")? {
                let bv = item.s("bvid");
                let page = item.n("page", 1);
                if bv.len() != 12
                    || !bv.starts_with("BV")
                    || !bv.bytes().all(|b| b.is_ascii_alphanumeric())
                    || !(1..=99999).contains(&page)
                {
                    continue;
                }
                if item["local"].is_string()
                    && p.arr("sources").iter().any(|v| v["asset"] == item["local"])
                {
                    continue;
                }
                let link = if page == 1 {
                    bv.to_string()
                } else {
                    format!("{bv}:{page}")
                };
                if p.arr("sources").iter().any(|v| v["link"] == link) {
                    continue;
                }
                let mut row = json!({"kind":"fill","link":link,"title":item["title"],"query":q,"analysis":{"attempts":0}});
                if item["local"].is_string() {
                    row["asset"] = item["local"].clone();
                    row["reusedLocal"] = json!(true);
                    row["download"] = json!({"attempts":0,"state":"existing","reused":true});
                    found = Some(row);
                    break;
                }
                if found.is_none() {
                    found = Some(row);
                }
            }
            if let Some(s) = found {
                let index = p.arr("sources").len();
                ensure!(index < 220, "候选数量超限");
                p["sources"].as_array_mut().unwrap().push(s);
                // Reserve the specific work and page before starting its download.
                self.save_flow(p)?;
                self.collect_source(p, index, c)?;
                self.phase(p, "select", 52, c)?;
                selected = planning::choose(self, p, c)?;
                tried.remove(&q);
            }
        }
        if p.b("limited") && !p.arr("gaps").is_empty() {
            bail!("站点限流，已停止本批采集，请稍后继续或补充本地素材")
        }
        self.phase(p, "draft", 56, c)?;
        let f = planning::compose(self, p, &selected, c)?;
        let k = f.s("id").to_string();
        p["pendingFilm"] = json!({"id":k,"digest":planning::digest(&f)?,"revision":1});
        self.save_flow(p)?;
        c.check()?;
        let film = self.commit_film(&f, true, true, false, Some(&k))?;
        self.sync_film(p, &film)?;
        clear(p, &["pendingFilm"]);
        self.save_flow(p)
    }
    fn pipeline(&self, p: &mut V, c: &Cancel) -> Result<()> {
        c.check()?;
        if let Some(k) = p["pendingFilm"]["id"].as_str() {
            if self
                .path(format!("projects/{}/project.json", id(k)?))?
                .exists()
            {
                let f = self.film(k)?;
                if f.n("revision", 0) == p["pendingFilm"].n("revision", 1) {
                    ensure!(
                        planning::digest(&f)? == p["pendingFilm"].s("digest"),
                        "中断后工程已修改，请手工核对"
                    );
                    self.sync_film(p, &f)?;
                } else {
                    ensure!(p["revision"] == f["revision"], "待恢复的工程版本已变化")
                }
            }
            clear(p, &["pendingFilm"]);
            self.save_flow(p)?;
        }
        if p["film"].is_null() {
            self.draft(p, c)?;
        }
        let f = self.reviewed(p, p.n("revision", 0))?;
        crate::review::legacy(p, &f);
        if !p.arr("pendingCandidates").is_empty() {
            let added = p.arr("pendingCandidates").to_vec();
            self.phase(p, "analyze", 5, c)?;
            for k in &added {
                let index = p
                    .arr("sources")
                    .iter()
                    .position(|s| s["kind"] == "local" && s["asset"] == *k)
                    .context("补充记录不在授权范围内")?;
                self.collect_source(p, index, c)?;
            }
            self.phase(p, "select", 50, c)?;
            self.reviewed(p, p.n("revision", 0))?;
            let message = self.extend_alternatives(p, &f, &added, c)?;
            clear(p, &["pendingCandidates"]);
            p["notes"]
                .as_array_mut()
                .context("制作记录无效")?
                .push(json!(message));
            // Reusing a preview is safe only for the exact same unmodified revision.
            if p["preview"]["id"].is_string()
                && p["preview"]["revision"] == f["revision"]
                && self
                    .file(p["preview"].s("id"), "file", None)
                    .is_ok_and(|path| hash_file(&path).is_ok_and(|v| v == p["preview"]["hash"]))
            {
                merge(p, json!({"state":"review","phase":"review","progress":78}));
                return Ok(());
            }
        }
        let exporting = p["spec"]["delivery"] == "export" || p["approved"] == f["revision"];
        if exporting && p["spec"]["delivery"] != "export" {
            self.check_approval(p, &f, c)?;
        }
        let stage = if exporting { "export" } else { "preview" };
        self.phase(p, stage, if exporting { 80 } else { 60 }, c)?;
        let result = self.step(
            p,
            if exporting {
                Step::Export
            } else {
                Step::Preview
            },
            c,
            |record| self.deliver(record, &f, stage, c),
        )?;
        if exporting {
            merge(
                p,
                json!({"state":"done","phase":"done","progress":100,"output":result["artifact"]}),
            );
        } else {
            merge(
                p,
                json!({"state":"review","phase":"review","progress":78,"preview":result["artifact"]}),
            );
        }
        Ok(())
    }
}
