//! A session owns its selected project, user messages and one-shot approvals.
//! Only this module maps a model request onto an engine command.
mod actions;
mod catalog;
mod constraints;
mod discovery;
mod intent;
mod parameters;
mod providers;
mod transport;
use crate::{common::*, storage::strings};
use rusqlite::Connection;
use std::{
    collections::VecDeque,
    sync::{Condvar, OnceLock},
};
fn tools() -> &'static [V] {
    static SCHEMA: OnceLock<Vec<V>> = OnceLock::new();
    SCHEMA.get_or_init(|| {
        serde_json::from_str(include_str!("agent/tools.json")).expect("bundled tools")
    })
}
#[derive(Default)]
struct Dialog {
    info: V,
    history: Vec<V>,
    messages: Vec<V>,
    pending: VecDeque<(String, bool)>,
    active: Option<Cancel>,
    test: bool,
    approval: V,
    answer: Option<bool>,
    damaged: usize,
}
impl Dialog {
    fn state(&self) -> V {
        json!({"current":self.info["id"],"history":self.history,"messages":self.messages,
   "pending":self.pending.iter().map(|v|&v.0).collect::<Vec<_>>(),"busy":self.active.is_some(),
   "streaming":self.active.is_some()&&!self.test,"approval":self.approval,"damaged":self.damaged})
    }
    fn open(&mut self, t: V) {
        self.messages = t.arr("messages").to_vec();
        self.info = t["info"].clone();
    }
    fn changed(&self, e: &Engine) {
        e.notify("chat", self.state());
    }
    fn save(&mut self, e: &Engine) -> Result<()> {
        e.verify()?;
        let mut db = lock(&e.db);
        let tx = db.transaction()?;
        let k = self.info.s("id");
        if !k.is_empty() {
            let record = json!({"info":self.info,"messages":self.messages}).to_string();
            ensure!(record.len() < 12 * 1024 * 1024, "会话记录过长，请新建会话");
            tx.execute(
                "INSERT OR REPLACE INTO conversations(id,updated,title,data) VALUES(?,?,?,?)",
                params![
                    id(k)?,
                    self.info.n("updated", 0),
                    self.info.s("title"),
                    record
                ],
            )?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO native_state(key,data) VALUES('chat',?)",
            [k],
        )?;
        tx.commit()?;
        if !k.is_empty() {
            self.history.retain(|v| v.s("id") != k);
            self.history.insert(0, self.info.clone());
        }
        Ok(())
    }
    fn stop(&mut self) {
        self.active = None;
        self.pending.clear();
        self.test = false;
        self.approval = V::Null;
        self.answer = None;
    }
    fn last(&self, tool: &str, field: &str) -> Vec<V> {
        self.messages
            .iter()
            .rev()
            .find(|v| v.s("tool") == tool && v[field].is_array())
            .map(|v| v.arr(field).to_vec())
            .unwrap_or_default()
    }
    fn context(&self, profile: &V) -> Vec<V> {
        // Only textual turns enter future model calls. Raw tool output, file
        // locations, thought blocks and provider-specific tokens are never replayed.
        // With a known window, fit the history together with tools and the
        // system prompt in parameters::apply. Keep legacy limits otherwise.
        let known = parameters::limit(parameters::selected(profile), "context").is_some();
        let mut budget = if known { 2 * 1024 * 1024 } else { 64000 };
        let mut h = vec![];
        for m in self
            .messages
            .iter()
            .rev()
            .filter(|m| matches!(m.s("role"), "assistant" | "user"))
            .take(if known { usize::MAX } else { 48 })
        {
            let size = if known {
                m.s("text").len()
            } else {
                m.s("text").chars().count()
            };
            if size > budget {
                break;
            }
            budget -= size;
            if size > 0 {
                h.push(json!({"role":m["role"],"content":m["text"]}));
            }
        }
        h.reverse();
        h.into_iter().skip_while(|m| m["role"] != "user").collect()
    }
}
fn transcript(record: &str, k: &str, workspace: &str) -> Result<V> {
    ensure!(record.len() <= 12 * 1024 * 1024, "会话超出上限");
    let t: V = serde_json::from_str(record)?;
    let info = &t["info"];
    id(k)?;
    ensure!(
        info["id"] == k
            && info["workspace"] == workspace
            && info["updated"].is_number()
            && info["title"].is_string()
            && t["messages"].is_array(),
        "会话与工作区不匹配"
    );
    for m in t.arr("messages") {
        ensure!(
            matches!(m.s("role"), "assistant" | "user" | "tool" | "error") && m["text"].is_string(),
            "会话消息损坏"
        );
        for field in ["results", "hits", "jobs"] {
            ensure!(
                m.get(field).is_none_or(|v| v.is_null() || v.is_array()),
                "会话附件类型无效"
            );
        }
        for field in ["film", "production"] {
            if !m[field].is_null() {
                id(m.s(field))?;
            }
        }
        for job in m.arr("jobs") {
            id(job.as_str().context("任务引用损坏")?)?;
        }
        for s in m.arr("results") {
            ensure!(
                s["title"].is_string()
                    && s["bvid"].is_string()
                    && (s["author"].is_null() || s["author"].is_string()),
                "会话结果损坏"
            );
            if !s["local"].is_null() {
                id(s.s("local"))?;
            }
        }
        for h in m.arr("hits") {
            id(h.s("asset"))?;
            ensure!(
                h["title"].is_string()
                    && h["label"].is_string()
                    && h.n("start", -1) >= 0
                    && h.n("end", 0) > h.n("start", 0),
                "会话镜头损坏"
            );
        }
    }
    Ok(t)
}
#[derive(Default)]
pub struct Agent {
    dialog: Mutex<Dialog>,
    signal: Condvar,
    config: Mutex<()>,
}
impl Agent {
    pub fn new(db: &Connection, key: &str) -> Result<Self> {
        let mut d = Dialog::default();
        let selected = db
            .query_row("SELECT data FROM native_state WHERE key='chat'", [], |r| {
                r.get::<_, String>(0)
            })
            .optional()?;
        for k in strings(db, "SELECT id FROM conversations ORDER BY updated DESC", [])? {
            let record = db.query_row("SELECT data FROM conversations WHERE id=?", [&k], |r| {
                r.get::<_, String>(0)
            })?;
            if let Ok(t) = transcript(&record, &k, key) {
                d.history.push(t["info"].clone());
                if selected.as_ref() == Some(&k) {
                    d.open(t);
                }
            } else {
                d.damaged += 1;
            }
        }
        Ok(Self {
            dialog: Mutex::new(d),
            signal: Condvar::new(),
            config: Mutex::new(()),
        })
    }
    pub fn stop(&self) {
        if let Some(c) = &lock(&self.dialog).active {
            c.stop(2);
        }
        self.signal.notify_all();
    }
    pub fn busy(&self) -> bool {
        lock(&self.dialog).active.is_some()
    }
    pub fn state(&self) -> V {
        lock(&self.dialog).state()
    }
}
impl Engine {
    pub fn agent_action(self: &Arc<Self>, action: &str, a: &V) -> Result<V> {
        match action {
            "start" => Ok(self.runtime.state()),
            "busy" => Ok(json!(self.agent.busy())),
            "state" => Ok(self.agent.state()),
            "stop" => {
                self.agent.stop();
                Ok(V::Null)
            }
            "send" | "test" => self.send_agent(a, action == "test"),
            "select" => {
                let mut d = lock(&self.agent.dialog);
                ensure!(d.active.is_none(), "请先停止当前回复");
                match a.s("op") {
                    "new" => d.open(V::Null),
                    "open" | "delete" => {
                        let k = id(a.s("id"))?;
                        ensure!(d.history.iter().any(|v| v["id"] == k), "找不到会话");
                        if a["op"] == "delete" {
                            lock(&self.db).execute("DELETE FROM conversations WHERE id=?", [k])?;
                            d.history.retain(|v| v["id"] != k);
                            if d.info["id"] == k {
                                d.open(V::Null);
                            }
                        } else {
                            let record = lock(&self.db).query_row(
                                "SELECT data FROM conversations WHERE id=?",
                                [k],
                                |r| r.get::<_, String>(0),
                            )?;
                            d.open(
                                transcript(&record, k, &self.key)
                                    .context("会话损坏，已保留原记录")?,
                            );
                        }
                    }
                    _ => bail!("会话操作无效"),
                }
                d.save(self)?;
                d.changed(self);
                Ok(V::Null)
            }
            "approve" => {
                let mut d = lock(&self.agent.dialog);
                ensure!(
                    d.approval.field("token").ok() == Some(a.field("token")?) && d.answer.is_none(),
                    "此申请已结束"
                );
                d.answer = Some(a.b("allow"));
                d.approval = V::Null;
                d.changed(self);
                self.agent.signal.notify_all();
                Ok(V::Null)
            }
            "collect" => {
                let (session, links) = {
                    let d = lock(&self.agent.dialog);
                    ensure!(!d.info.b("archivedSource"), "旧版会话只读");
                    let item = d
                        .messages
                        .get(a.n("index", -1) as usize)
                        .context("请选择查询结果")?;
                    ensure!(
                        a.s("project") == d.info.s("project"),
                        "当前项目已变化，请切回原项目或新建对话"
                    );
                    ensure!(
                        item["tool"] == "bili_search" && (1..=30).contains(&a.arr("numbers").len()),
                        "请选择要下载的作品"
                    );
                    let links = a
                        .arr("numbers")
                        .iter()
                        .map(|n| {
                            intent::reference(
                                item.arr("results")
                                    .get(n.as_u64().context("序号无效")? as usize)
                                    .context("作品不存在")?,
                            )
                        })
                        .collect::<Result<Vec<_>>>()?;
                    (d.info.field("id")?.to_string(), links)
                };
                let result=self.catalog_action("submit_download",&json!({"links":links,"project":a["project"],"session":session,"category":a.name("category","助手收集")}))?;
                let mut d = lock(&self.agent.dialog);
                if d.info["id"] == session {
                    let jobs = result
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|v| &v["id"])
                        .collect::<Vec<_>>();
                    d.messages.push(json!({"role":"tool","tool":"submit_download","text":format!("手动提交 {} 条",jobs.len()),"jobs":jobs}));
                    d.save(self)?;
                    d.changed(self);
                }
                Ok(result)
            }
            _ => bail!("未知助手命令"),
        }
    }
    fn send_agent(self: &Arc<Self>, a: &V, test: bool) -> Result<V> {
        let start = Instant::now();
        let text = a.s("text").trim().to_string();
        ensure!(
            test || !text.is_empty() && text.chars().count() <= 12000,
            "请发送 1 至 12000 个字符"
        );
        let gate = lock(&self.agent.config);
        let mut d = lock(&self.agent.dialog);
        ensure!(
            test || !d.info.b("archivedSource"),
            "旧版会话只读，请新建会话"
        );
        if !test && !d.info.is_null() {
            ensure!(
                a.s("project") == d.info.s("project"),
                "当前项目已变化，请切回原项目或新建对话"
            );
        }
        if d.active.is_some() {
            ensure!(
                !test
                    && !d.test
                    && matches!(a.s("mode"), "steer" | "followUp")
                    && d.pending.len() < 12,
                "正在回复或准备中，请稍等"
            );
            if a["mode"] == "steer" {
                if !d.approval.is_null() {
                    d.answer = Some(false);
                    d.approval = V::Null;
                    self.agent.signal.notify_all();
                }
                d.pending.push_front((text, true));
            } else {
                d.pending.push_back((text, false));
            }
            d.changed(self);
            return Ok(V::Null);
        }
        let (profile, secret) = if test && a.b("draft") {
            providers::draft(a)?
        } else {
            providers::account()?
        };
        let c = Cancel::new();
        let project = a.s("project").to_owned();
        if !test {
            self.project_exists(&project)?;
            if d.info.is_null() {
                d.info = json!({"id":uid(),"workspace":self.key,"project":project,"title":text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(26).collect::<String>()});
            }
            merge(
                &mut d.info,
                json!({"profile":profile["id"],"model":profile["selected"],"updated":now()}),
            );
            d.messages.push(json!({"role":"user","text":text}));
            if let Err(e) = d.save(self) {
                d.messages.pop();
                return Err(e);
            }
        }
        d.active = Some(c.clone());
        d.test = test;
        let session = d.info.s("id").to_string();
        d.changed(self);
        drop(d);
        drop(gate);
        if test {
            let res = transport::request(
                &profile,
                &secret,
                &[json!({"role":"user","content":"连接测试，只回复 OK。"})],
                None,
                &uid(),
                &c,
                |_| {},
            );
            let mut d = lock(&self.agent.dialog);
            d.stop();
            d.changed(self);
            res?;
            return Ok(json!(start.elapsed().as_millis()));
        }
        let engine = self.clone();
        let confirm = a["confirmAI"].as_bool().unwrap_or(true);
        let worker = std::thread::Builder::new()
            .name("tang-agent".into())
            .spawn(move || {
                let e = &engine;
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let run = Conversation {
                        e,
                        c: &c,
                        session: &session,
                        project: &project,
                        confirm,
                    };
                    run.prompt(&profile, &secret, text)
                }))
                .unwrap_or_else(|_| Err(anyhow!("助手无法完成请求")));
                let mut d = lock(&e.agent.dialog);
                if let Err(err) = result {
                    let error = if c.reason() != 0 {
                        "已停止回复".to_string()
                    } else {
                        err.to_string().replace(&secret, "[已隐藏]")
                    };
                    d.messages.push(json!({"role":"error","text":error}));
                }
                d.stop();
                d.info["updated"] = json!(now());
                if let Err(err) = d.save(e) {
                    e.notify("warning", json!(format!("会话未保存 · {err}")));
                }
                d.changed(e);
            });
        if let Err(err) = worker {
            let mut d = lock(&self.agent.dialog);
            d.stop();
            d.changed(self);
            return Err(err.into());
        }
        Ok(V::Null)
    }
}
struct Conversation<'a> {
    e: &'a Arc<Engine>,
    c: &'a Cancel,
    session: &'a str,
    project: &'a str,
    confirm: bool,
}
#[derive(Default)]
struct Turn {
    user: String,
    rows: Vec<V>,
    hits: Vec<V>,
    local: Vec<V>,
    pinned: bool,
    denied: bool,
    limited: bool,
    submitted: bool,
    writes: Vec<String>,
}
impl Turn {
    fn new(user: String, d: &Dialog) -> Self {
        Self {
            pinned: intent::prior(&user),
            user,
            rows: d.last("bili_search", "results"),
            hits: d.last("semantic_search", "hits"),
            local: d.last("library_search", "results"),
            ..Default::default()
        }
    }
}
impl Conversation<'_> {
    fn approve(&self, t: &mut Turn, op: &str, mut request: V) -> Result<()> {
        self.c.check()?;
        ensure!(
            !t.denied && !t.writes.iter().any(|s| s == op),
            "本轮已提交相同操作或已被拒绝"
        );
        let mut d = lock(&self.e.agent.dialog);
        ensure!(
            !d.pending.front().is_some_and(|(_, steer)| *steer),
            "已收到新的用户指令，上一操作未执行"
        );
        ensure!(
            d.approval.is_null() && d.info["id"] == self.session,
            "会话已切换或还有其他申请"
        );
        request["token"] = json!(uid());
        d.approval = request;
        d.answer = None;
        d.changed(self.e);
        let started = Instant::now();
        loop {
            self.c.check()?;
            if let Some(ok) = d.answer.take() {
                if !ok {
                    t.denied = true;
                    bail!("用户未批准本次操作，请勿再次申请")
                }
                t.writes.push(op.into());
                drop(d);
                self.e.verify()?;
                return Ok(());
            }
            ensure!(started.elapsed().as_secs() < 600, "本次申请已过期");
            d = self
                .e
                .agent
                .signal
                .wait_timeout(d, Duration::from_secs(1))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
    fn prompt(&self, p: &V, secret: &str, start: String) -> Result<()> {
        let e = self.e;
        let anth = p["api"] == "anthropic-messages";
        let (mut t, mut input) = {
            let d = lock(&e.agent.dialog);
            (Turn::new(start, &d), d.context(p))
        };
        let mut used = 0;
        for _ in 0..32 {
            self.c.check()?;
            let mut index = None;
            let mut update = |text: &str| {
                if text.is_empty() {
                    return;
                }
                let mut d = lock(&e.agent.dialog);
                let i = *index.get_or_insert_with(|| {
                    let i = d.messages.len();
                    d.messages.push(json!({"role":"assistant"}));
                    i
                });
                d.messages[i]["text"] = json!(text);
                d.changed(e);
            };
            let answer = transport::request(
                p,
                secret,
                &input,
                Some(&t.user),
                self.session,
                self.c,
                &mut update,
            )?;
            update(&answer.text);
            let calls = answer.calls()?;
            ensure!(used + calls.len() <= 10, "单轮工具次数达到上限，请缩小范围");
            used += calls.len();
            input.push(answer.assistant(anth, &calls));
            let mut blocks = vec![];
            for call in &calls {
                self.c.check()?;
                e.verify()?;
                if lock(&e.agent.dialog)
                    .pending
                    .front()
                    .is_some_and(|(_, steer)| *steer)
                {
                    t.denied = true;
                }
                let mut item = json!({"role":"tool","tool":call.name,"text":"正在处理"});
                let i = {
                    let mut d = lock(&e.agent.dialog);
                    let i = d.messages.len();
                    d.messages.push(item.clone());
                    d.changed(e);
                    i
                };
                let (output, failed) = match self.invoke(&mut t, &call.name, &call.args, &mut item)
                {
                    Ok(v) => (v, false),
                    Err(err) => {
                        let msg = err.to_string().replace(secret, "[已隐藏]");
                        if msg.contains("限流") {
                            t.limited = true;
                        }
                        merge(&mut item, json!({"role":"error","text":msg}));
                        let safe = if msg.contains('/') || msg.contains('\\') || msg.len() > 480 {
                            "当前操作未完成，请查看工作台提示"
                        } else {
                            &msg
                        };
                        (json!({"error":safe}), true)
                    }
                };
                {
                    let mut d = lock(&e.agent.dialog);
                    d.messages[i] = item;
                    d.info["updated"] = json!(now());
                    d.save(e)?;
                    d.changed(e);
                }
                let content = output.to_string();
                if anth {
                    blocks.push(json!({"type":"tool_result","tool_use_id":call.id,"content":content,"is_error":failed}));
                } else {
                    input.push(json!({"role":"tool","tool_call_id":call.id,"content":content}));
                }
            }
            if !blocks.is_empty() {
                input.push(json!({"role":"user","content":blocks}));
            }
            let mut d = lock(&e.agent.dialog);
            if d.pending
                .front()
                .is_some_and(|(_, steer)| calls.is_empty() || *steer)
            {
                let (text, _) = d.pending.pop_front().unwrap();
                t = Turn::new(text.clone(), &d);
                d.messages.push(json!({"role":"user","text":text}));
                d.save(e)?;
                d.changed(e);
                input.push(json!({"role":"user","content":text}));
                used = 0;
            } else if calls.is_empty() {
                // Text, even valid JSON describing a tool, is never a tool
                // event. Keep the provider's response but clearly indicate
                // that the requested handoff did not take place.
                if used == 0 && intent::suggested_tools(&t.user) == intent::DELIVERY {
                    d.messages.push(json!({"role":"error","text":"本轮模型只回复了文字，没有发起导出。请在制作中心核对审片版本，选择「确认并导出」。"}));
                }
                return Ok(());
            }
        }
        bail!("会话轮次过多，请缩小范围")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tool_set() {
        assert_eq!(
            tools().iter().map(|t| t.s("name")).collect::<Vec<_>>(),
            tang_protocol::TOOLS
        );
    }
}
