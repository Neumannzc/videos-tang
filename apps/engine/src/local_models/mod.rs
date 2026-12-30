//! Per-user model store shared by workspace engines. Catalog identities and
//! file lists are compiled into tangd. No metadata from a mirror is trusted.
mod hardware;
mod tasks;
use crate::{analysis, common::*, vault};
use std::{
    collections::BTreeMap,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
};
const SPEC: &str = include_str!("../../../../packaging/native/models.json");
const SOURCES: [&str; 6] = ["auto", "hf", "mirror", "github", "custom", "offline"];
type Stamp = Vec<(u64, u64, u64, i64, i64)>;
pub struct Store {
    home: PathBuf,
    catalog: V,
    verified: Mutex<BTreeMap<PathBuf, Stamp>>,
    running: Mutex<Option<(String, Cancel)>>,
}
struct ContextDir {
    base: PathBuf,
    cfg: V,
}
fn record(dir: &Path, name: &str, default: V) -> Result<V> {
    let path = inside(dir, name)?;
    if !path.try_exists()? {
        return Ok(default);
    }
    let data = read_json(&path)?;
    ensure!(data.is_object(), "本地模型记录损坏 · {name}");
    Ok(data)
}
fn bytes(item: &V) -> i64 {
    item["files"]
        .as_object()
        .unwrap()
        .values()
        .map(|f| f.n("bytes", 0))
        .sum()
}
fn download_size(item: &V) -> i64 {
    item.arr("artifacts").iter().map(|f| f.n("bytes", 0)).sum()
}
fn sources(item: &V) -> Vec<&'static str> {
    let mut opts = vec!["auto", "custom"];
    let files = item.arr("artifacts");
    if item["derivedFrom"].is_string()
        || files
            .iter()
            .all(|f| f.s("url").starts_with("https://huggingface.co/"))
    {
        opts.extend(["hf", "mirror"]);
    } else if item["derivedFrom"].is_string()
        || files
            .iter()
            .any(|f| f.s("url").starts_with("https://github.com/"))
    {
        opts.push("github");
    }
    opts
}
fn validate_mirror(s: &str) -> Result<()> {
    if s.is_empty() {
        return Ok(());
    }
    let url = url::Url::parse(text(s, 2048)?)?;
    ensure!(
        url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && (url.scheme() == "https"
                || url.scheme() == "http"
                    && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))),
        "镜像必须是 HTTPS 目录地址或本机 HTTP 地址，不含凭据和参数"
    );
    Ok(())
}
impl Store {
    pub fn new() -> Result<Self> {
        let home = vault::data_dir()?.join("local-models");
        mkdir(&home)?;
        Ok(Self {
            home,
            catalog: serde_json::from_str(SPEC)?,
            verified: Mutex::new(BTreeMap::new()),
            running: Mutex::new(None),
        })
    }
    fn guard(&self, name: &str, shared: bool) -> Result<File> {
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(self.home.join(name))?;
        if shared {
            file.lock_shared()?
        } else {
            file.try_lock()
                .map_err(|_| anyhow!("有其他工作区正在使用模型或处理下载"))?
        }
        Ok(file)
    }
    fn context(&self) -> Result<ContextDir> {
        let cfg = record(
            &self.home,
            "settings.json",
            json!({"device":"auto","source":"auto","mirror":""}),
        )?;
        ensure!(SOURCES.contains(&cfg.s("source")), "模型下载源配置异常");
        validate_mirror(cfg.s("mirror"))?;
        let base = if let Some(path) = cfg["folder"].as_str() {
            let parent = Path::new(path);
            ensure!(
                parent.is_absolute() && parent.is_dir() && parent.canonicalize()? == parent,
                "模型磁盘未连接，请重新选择目录"
            );
            parent.join("TangVideoModels")
        } else {
            self.home.join("store")
        };
        mkdir(&base)?;
        Ok(ContextDir { base, cfg })
    }
    fn item(&self, id: &str) -> Result<&V> {
        let item = &self.catalog[id];
        ensure!(item.b("verified"), "未知组件或版本尚未开放");
        Ok(item)
    }
    pub fn busy(&self) -> bool {
        lock(&self.running).is_some()
    }
    pub fn stop(&self) {
        if let Some((_, c)) = lock(&self.running).as_ref() {
            c.stop(1)
        }
    }
    fn installed(&self, base: &Path, id: &str) -> bool {
        let Ok(item) = self.item(id) else {
            return false;
        };
        let Ok(dir) = inside(base, id) else {
            return false;
        };
        record(&dir, ".installed", V::Null)
            .is_ok_and(|v| v["digest"] == sha(item["files"].to_string()))
    }
    fn active_at(&self, base: &Path, kind: &str) -> Option<String> {
        let a = record(base, "active.json", json!({})).ok()?;
        let id = a[kind].as_str()?;
        (self.item(id).ok()?["kind"] == kind
            && self.installed(base, id)
            && self.installed(base, "cpu"))
        .then(|| id.to_owned())
    }
    pub fn active(&self, kind: &str) -> Option<String> {
        self.active_at(&self.context().ok()?.base, kind)
    }
    pub fn signature(&self, kind: &str) -> String {
        self.active(kind)
            .map(|id| sha(self.catalog[&id]["files"].to_string()))
            .unwrap_or_default()
    }
    fn stamp(&self, dir: &Path, item: &V) -> Result<Stamp> {
        let files = item["files"].as_object().unwrap();
        for entry in fs::read_dir(dir)? {
            let e = entry?;
            let name = e.file_name();
            ensure!(
                e.file_type()?.is_file()
                    && (name == ".installed" || files.contains_key(name.to_str().unwrap_or(""))),
                "模型目录含未知文件或链接"
            );
        }
        files
            .iter()
            .map(|(name, f)| {
                let meta = fs::symlink_metadata(inside(dir, name)?)?;
                ensure!(
                    meta.is_file() && meta.len() == f.n("bytes", 0) as u64,
                    "文件大小不符 · {name}"
                );
                Ok((
                    meta.dev(),
                    meta.ino(),
                    meta.len(),
                    meta.ctime(),
                    meta.ctime_nsec(),
                ))
            })
            .collect()
    }
    fn verify(&self, dir: &Path, item: &V, c: &Cancel) -> Result<()> {
        let stamp = self.stamp(dir, item)?;
        c.check()?;
        if lock(&self.verified).get(dir) == Some(&stamp) {
            return Ok(());
        }
        for (name, meta) in item["files"].as_object().unwrap() {
            ensure!(
                copy_hash(&inside(dir, name)?, None, c)? == meta.s("sha256"),
                "SHA-256 校验失败 · {name}"
            );
        }
        ensure!(stamp == self.stamp(dir, item)?, "校验过程中组件发生变化");
        lock(&self.verified).insert(dir.to_owned(), stamp);
        Ok(())
    }
    fn checked(&self, base: &Path, id: &str, c: &Cancel) -> Result<PathBuf> {
        let item = self.item(id)?;
        ensure!(
            self.installed(base, id),
            "请先在设置 → 本地模型中安装 {}",
            item.s("name")
        );
        let dir = inside(base, id)?;
        self.verify(&dir, item, c)?;
        Ok(dir)
    }
    fn hardware(&self, ctx: &ContextDir) -> Result<V> {
        let mut hw = hardware::detect(&ctx.base, ctx.cfg.s("device"))?;
        for id in ["cpu", "cuda"] {
            hw[format!("{id}Installed")] = json!(self.installed(&ctx.base, id));
        }
        Ok(hw)
    }
    pub fn inspect(&self, method: &str) -> Result<V> {
        let ctx = self.context()?;
        let hw = self.hardware(&ctx)?;
        if method == "runtime.hardware" {
            return Ok(hw);
        }
        let base = &ctx.base;
        let active = record(base, "active.json", json!({}))?;
        let mut rows = vec![];
        let mut tasks = vec![];
        let mut storage = 0;
        let mut runtimes = 0;
        for (id, item) in self.catalog.as_object().unwrap() {
            let installed = self.installed(base, id);
            let size = bytes(item);
            let download = download_size(item);
            let conversion = self.conversion(item, "hf", "").map(|p| {
                download_size(p)
                    + p.arr("conversionTools")
                        .iter()
                        .map(|a| a.n("bytes", 0))
                        .sum::<i64>()
            });
            if installed {
                if item["kind"] == "runtime" {
                    runtimes += size
                } else {
                    storage += size
                }
            }
            let kind = item.s("kind");
            let (fit, reason) = hardware::fit(
                &hw,
                item,
                if installed { 0 } else { size + download },
                hw.b("cudaInstalled"),
            );
            let task = self.task(base, id)?;
            if task.is_object() {
                tasks.push(task)
            }
            let last = record(base, &format!("last-{id}.json"), V::Null)?;
            let benchmark = record(base, &format!("bench-{id}.json"), V::Null)?;
            let gpu = hw.b("cudaInstalled")
                && !hw["selected"].is_null()
                && hw["selected"].n("free", 0) >= item.n("vram", 0) * 1048576;
            let reference = if gpu {
                &item["reference"]["cuda"]
            } else {
                &item["reference"]["cpu"]
            };
            let hardware = if gpu {
                hw["selected"].s("name")
            } else {
                hw.s("cpu")
            };
            let estimate = (reference.s("hardware") == hardware).then_some(reference);
            let mut row = fields(
                item,
                &[
                    "name",
                    "kind",
                    "precision",
                    "version",
                    "usage",
                    "ram",
                    "vram",
                    "verified",
                ],
            );
            merge(
                &mut row,
                json!({"id":id,"installed":installed,"active":active[kind]==*id && installed,
                "size":size,"download":download,"conversionDownload":conversion,"fit":fit,"reason":reason,"sources":sources(item),
                "benchmark":benchmark,"last":last,"estimate":estimate}),
            );
            rows.push(row);
        }
        Ok(
            json!({"hardware":hw,"items":rows,"tasks":tasks,"settings":ctx.cfg,
            "storage":{"location":base,"weights":storage,"runtimes":runtimes,"cache":dir_size(&inside(base,"cache")?)}}),
        )
    }
    fn configure(&self, a: &V) -> Result<V> {
        let _write = self.guard(".writer", false)?;
        let _use = self.guard(".inference", false)?;
        let mut cfg = record(
            &self.home,
            "settings.json",
            json!({"device":"auto","source":"auto","mirror":""}),
        )?;
        match a.field("action")? {
            "directory" => {
                let parent = Path::new(a.field("folder")?);
                ensure!(parent.is_absolute() && parent.is_dir(), "请选择现有目录");
                let parent = parent.canonicalize()?;
                std::env::join_paths([&parent]).context("路径不能包含冒号")?;
                let target = inside(&parent, "TangVideoModels")?;
                mkdir(&target)?;
                cfg["folder"] = json!(parent);
            }
            "default" => cfg["folder"] = V::Null,
            "settings" => {
                if let Some(source) = a["source"].as_str() {
                    ensure!(SOURCES.contains(&source), "无效来源");
                    cfg["source"] = json!(source);
                }
                if let Some(url) = a["mirror"].as_str() {
                    validate_mirror(url.trim())?;
                    cfg["mirror"] = json!(url.trim().trim_end_matches('/'));
                }
                ensure!(
                    cfg["source"] != "custom" || !cfg.s("mirror").is_empty(),
                    "请填写镜像地址"
                );
                if let Some(device) = a["device"].as_str() {
                    ensure!(
                        matches!(device, "auto" | "cpu")
                            || self
                                .hardware(&self.context()?)?
                                .arr("gpus")
                                .iter()
                                .any(|g| g["uuid"] == device),
                        "设备不存在"
                    );
                    cfg["device"] = json!(device);
                }
            }
            "clear" => {
                let base = self.context()?.base;
                Stage::recover(&base, "local-models")?;
                for (id, item) in self.catalog.as_object().unwrap() {
                    self.clear_cache(&base, item, true)?;
                    if !self.task(&base, id)?.is_null() {
                        save(&base.join(format!("task-{id}.json")), &json!({}))?
                    }
                }
            }
            _ => bail!("无效存储操作"),
        }
        save(&self.home.join("settings.json"), &cfg)?;
        self.inspect("runtime.models")
    }
    fn manage(&self, method: &str, a: &V) -> Result<V> {
        let _write = self.guard(".writer", false)?;
        let _lease = self.guard(".inference", false)?;
        let ctx = self.context()?;
        let base = &ctx.base;
        let id = a.field("id")?;
        let item = self.item(id)?;
        let kind = item.s("kind");
        let mut active = record(base, "active.json", json!({}))?;
        let c = Cancel::new();
        if method == "runtime.model.remove" {
            ensure!(self.installed(base, id), "组件未安装");
            ensure!(
                id != "cpu"
                    || !self
                        .catalog
                        .as_object()
                        .unwrap()
                        .iter()
                        .any(|(k, v)| v["kind"] != "runtime" && self.installed(base, k)),
                "仍有模型依赖 CPU 环境"
            );
            let dir = inside(base, id)?;
            let names = item["files"].as_object().unwrap();
            let mut paths = vec![];
            for e in fs::read_dir(&dir)? {
                let e = e?;
                ensure!(
                    e.file_type()?.is_file()
                        && (e.file_name() == ".installed"
                            || names.contains_key(e.file_name().to_str().unwrap_or(""))),
                    "目录含其他文件，请先移出"
                );
                paths.push(e.path());
            }
            if active[kind] == id {
                active[kind] = V::Null;
                save(&base.join("active.json"), &active)?;
            }
            for p in paths {
                fs::remove_file(p)?
            }
            fs::remove_dir(&dir)?;
            lock(&self.verified).remove(&dir);
            let task = inside(base, format!("task-{id}.json"))?;
            if task.exists() {
                fs::remove_file(task)?;
            }
        } else {
            ensure!(kind != "runtime", "请在硬件概览选择推理设备");
            let dir = self.checked(base, id, &c)?;
            let request =
                json!({"op":kind,"dir":dir,"benchmark":method=="runtime.model.benchmark"});
            let report = self.execute(&ctx, &request, &[id], &c)?;
            if method == "runtime.model.benchmark" {
                save(&base.join(format!("bench-{id}.json")), &report)?;
                return Ok(report);
            }
            active[kind] = json!(id);
            save(&base.join("active.json"), &active)?;
        }
        Ok(json!(true))
    }
    fn execute(&self, ctx: &ContextDir, request: &V, ids: &[&str], c: &Cancel) -> Result<V> {
        let base = &ctx.base;
        let cpu = self.checked(base, "cpu", c)?;
        let pref = ctx.cfg.s("device");
        let mut device = String::from("cpu");
        let mut fallback = None;
        let mut result = None;
        if pref != "cpu" && self.installed(base, "cuda") {
            let attempt = (|| -> Result<(String, V)> {
                let hw = self.hardware(ctx)?;
                let gpu = &hw["selected"];
                let uuid = gpu.field("uuid").context("未找到兼容的 NVIDIA 设备")?;
                let need = ids
                    .iter()
                    .map(|id| self.catalog[*id].n("vram", 0))
                    .max()
                    .unwrap_or(0);
                ensure!(gpu.n("free", 0) >= need * 1048576, "可用显存不足");
                let lib = self.checked(base, "cuda", c)?;
                let output = analysis::run(request, c, Some(&lib), Some(uuid))?;
                ensure!(output.n("launches", 0) > 0, "未检测到 CUDA 计算");
                Ok((uuid.to_owned(), output))
            })();
            match attempt {
                Ok((id, v)) => {
                    device = id;
                    result = Some(v);
                }
                Err(e) => {
                    c.check()?;
                    fallback = Some(format!("{e:#}"));
                }
            }
        } else if !matches!(pref, "auto" | "cpu") {
            fallback = Some("尚未安装 CUDA 环境".into())
        }
        let mut out = match result {
            Some(v) => v,
            None => analysis::run(request, c, Some(&cpu), None)?,
        };
        out["device"] = json!(device);
        out["fallback"] = json!(fallback);
        out["time"] = json!(now());
        for id in ids {
            let stats = fields(
                &out,
                &[
                    "device", "fallback", "time", "peakRam", "peakVram", "launches",
                ],
            );
            let _ = save(&base.join(format!("last-{id}.json")), &stats);
        }
        Ok(out)
    }
    pub fn infer(&self, mut request: V, c: &Cancel) -> Result<V> {
        if !request.b("vision") && !request.b("voice") {
            return Ok(analysis::run(&request, c, None, None)?["result"].take());
        }
        let _lease = self.guard(".inference", true)?;
        let ctx = self.context()?;
        let mut ids = vec![];
        for kind in ["vision", "voice"] {
            if !request.b(kind) {
                continue;
            }
            let id = self.active_at(&ctx.base, kind).with_context(|| {
                format!(
                    "请在设置 → 本地模型启用{}",
                    if kind == "vision" {
                        "图文检索"
                    } else {
                        "语音识别"
                    }
                )
            })?;
            let dir = self.checked(&ctx.base, &id, c)?;
            if request["op"] == "text" {
                request["dir"] = json!(dir)
            } else {
                request[format!("{kind}Dir")] = json!(dir)
            }
            ids.push(id);
        }
        let refs = ids.iter().map(String::as_str).collect::<Vec<_>>();
        Ok(self.execute(&ctx, &request, &refs, c)?["result"].take())
    }
}

impl Engine {
    pub fn model_action(self: &Arc<Self>, method: &str, a: &V) -> Result<V> {
        let store = &self.runtime.models;
        let result = match method {
            "runtime.model.storage" if a["action"].is_null() => store.inspect("runtime.models")?,
            "runtime.model.storage" => store.configure(a)?,
            "runtime.model.import" => self.import_model(a)?,
            "runtime.model.download" | "runtime.model.control" => self.download_model(method, a)?,
            "runtime.model.activate" | "runtime.model.remove" | "runtime.model.benchmark" => {
                store.manage(method, a)?
            }
            _ => bail!("未知模型操作"),
        };
        self.refresh();
        Ok(result)
    }
}
