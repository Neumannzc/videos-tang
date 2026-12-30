use super::*;
use crate::process::{isolated, pipe};
const WORKER: &str = include_str!("transfer.py");

impl Store {
    fn task_path(base: &Path, id: &str) -> PathBuf {
        base.join(format!("task-{id}.json"))
    }
    pub(super) fn task(&self, base: &Path, id: &str) -> Result<V> {
        let mut t = record(base, &format!("task-{id}.json"), V::Null)?;
        if t["id"] != id {
            return Ok(V::Null);
        }
        // A killed engine can't update its final state. The OS releases the
        // process lock, and the next client can safely resume the partial file.
        if t["state"] == "running" && self.guard(&format!(".task-{id}"), false).is_ok() {
            t["state"] = json!("paused");
            t["speed"] = json!(0);
        }
        Ok(t)
    }
    pub(super) fn conversion(&self, item: &V, source: &str, mirror: &str) -> Option<&V> {
        let parent = item["derivedFrom"].as_str()?;
        (matches!(source, "hf" | "mirror") || (source == "auto" && mirror.is_empty()))
            .then(|| &self.catalog[parent])
    }
    fn payload<'a>(&'a self, item: &'a V, source: &str, mirror: &str) -> Vec<&'a V> {
        match self.conversion(item, source, mirror) {
            Some(parent) => parent
                .arr("artifacts")
                .iter()
                .chain(parent.arr("conversionTools"))
                .collect(),
            None => item.arr("artifacts").iter().collect(),
        }
    }
    pub(super) fn clear_cache(&self, base: &Path, item: &V, all: bool) -> Result<()> {
        for a in item
            .arr("artifacts")
            .iter()
            .chain(item.arr("conversionTools"))
        {
            let path = inside(base, format!("cache/{}.part", a.s("sha256")))?;
            if path.is_file() && (all || path.metadata()?.len() != a.n("bytes", 0) as u64) {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }
    fn cancel_task(&self, base: &Path, task: &V) -> Result<()> {
        let item = self.item(task.field("id")?)?;
        self.clear_cache(base, item, false)?;
        if task.b("convert") {
            self.clear_cache(base, self.item(item.field("derivedFrom")?)?, false)?;
        }
        if task.b("dependency") {
            self.clear_cache(base, self.item("cpu")?, false)?;
        }
        fs::remove_file(Self::task_path(base, task.s("id")))?;
        Ok(())
    }
    fn check_space(&self, ctx: &ContextDir, items: &[&str], source: Option<&str>) -> Result<i64> {
        let base = &ctx.base;
        Stage::recover(base, "local-models")?;
        let mut total = 0;
        let mut needed = 16 * 1048576;
        for id in items {
            let item = self.item(id)?;
            needed += bytes(item);
            if let Some(source) = source {
                let mirror = ctx.cfg.s("mirror");
                if self.conversion(item, source, mirror).is_some() {
                    needed += 256 * 1048576;
                }
                for a in self.payload(item, source, mirror) {
                    total += a.n("bytes", 0);
                    let cached = inside(base, format!("cache/{}.part", a.s("sha256")))?;
                    let have = cached.metadata().map_or(0, |m| m.len() as i64);
                    needed += (a.n("bytes", 0) - have).max(0);
                }
            }
        }
        ensure!(
            free(base) >= needed as u64,
            "模型目录可用空间不足，需约 {} MiB",
            needed / 1048576
        );
        Ok(total)
    }
    fn selftest(&self, base: &Path, id: &str, dir: &Path, c: &Cancel) -> Result<()> {
        let kind = self.item(id)?.s("kind");
        if kind == "runtime" {
            analysis::run(
                &json!({"op":"runtime","cuda":id=="cuda"}),
                c,
                Some(dir),
                None,
            )?;
        } else {
            let lib = self.checked(base, "cpu", c)?;
            analysis::run(&json!({"op":kind,"dir":dir}), c, Some(&lib), None)?;
        }
        Ok(())
    }
}

impl Engine {
    fn install_model(
        &self,
        ctx: &ContextDir,
        id: &str,
        mut job: V,
        c: &Cancel,
        mut report: impl FnMut(V) -> Result<()>,
    ) -> Result<()> {
        let store = &self.runtime.models;
        let base = &ctx.base;
        let item = store.item(id)?;
        let target = inside(base, id)?;
        ensure!(!target.try_exists()?, "组件已安装或目标目录已存在");
        let stage = Stage::tracked(base, "local-models")?;
        let component = stage.0.join("component");
        mkdir(&component)?;
        if job["path"].is_null() {
            job["convert"] = json!(store.conversion(item, job.s("source"), ctx.cfg.s("mirror")));
        }
        let cache = inside(base, "cache")?;
        mkdir(&cache)?;
        merge(
            &mut job,
            json!({"id":id,"target":component,"cache":cache,"item":item,"mirror":ctx.cfg["mirror"]}),
        );
        let py = self.runtime.require("python", c)?.join("bin/python3.12");
        let mut cmd = isolated(py);
        cmd.args(["-I", "-B", "-c", WORKER])
            .current_dir(&stage.0)
            .env("HOME", &stage.0)
            .env("TMPDIR", &stage.0)
            .env("OPENBLAS_NUM_THREADS", "1");
        let mut pending = Vec::new();
        pipe(&mut cmd, &serde_json::to_vec(&job)?, c, 21600, 0, |chunk| {
            pending.extend_from_slice(chunk);
            ensure!(pending.len() < 65536, "下载进度无效");
            while let Some(end) = pending.iter().position(|&b| b == b'\n') {
                let progress = serde_json::from_slice::<V>(&pending[..end])?;
                pending.drain(..=end);
                report(progress)?;
            }
            Ok(())
        })?;
        report(json!({"phase":"校验与试运行","speed":0}))?;
        store.verify(&component, item, c)?;
        store.selftest(base, id, &component, c)?;
        c.check()?;
        save(
            &component.join(".installed"),
            &json!({"digest":sha(item["files"].to_string())}),
        )?;
        fs::rename(&component, &target)?;
        sync_dir(base)?;
        let mut verified = lock(&store.verified);
        if let Some(stamp) = verified.remove(&component) {
            verified.insert(target, stamp);
        }
        Ok(())
    }
    pub(super) fn import_model(&self, a: &V) -> Result<V> {
        let store = &self.runtime.models;
        let _guard = store.guard(".writer", false)?;
        let ctx = store.context()?;
        let id = a.field("id")?;
        let item = store.item(id)?;
        let path = Path::new(a.field("path")?);
        ensure!(
            path.is_absolute() && !path.is_symlink() && (path.is_file() || path.is_dir()),
            "请选择本地组件包或目录"
        );
        if item["kind"] != "runtime" {
            ensure!(store.installed(&ctx.base, "cpu"), "请先导入 CPU 推理环境")
        }
        store.check_space(&ctx, &[id], None)?;
        self.install_model(&ctx, id, json!({"path":path}), &Cancel::new(), |_| Ok(()))?;
        let record = Store::task_path(&ctx.base, id);
        if record.is_file() {
            fs::remove_file(record)?;
        }
        Ok(json!(true))
    }
    pub(super) fn download_model(self: &Arc<Self>, method: &str, a: &V) -> Result<V> {
        let store = &self.runtime.models;
        let id = a.field("id")?;
        let item = store.item(id)?;
        let action = if method == "runtime.model.download" {
            "download"
        } else {
            a.field("action")?
        };
        if matches!(action, "pause" | "cancel") {
            if let Some((name, c)) = lock(&store.running).as_ref() {
                ensure!(name == id, "请操作当前下载任务");
                c.stop(if action == "pause" { 1 } else { 2 });
                return Ok(json!(true));
            }
        }
        let writer = store.guard(".writer", false)?;
        let ctx = store.context()?;
        let base = &ctx.base;
        let previous = store.task(base, id)?;
        let lease = store.guard(&format!(".task-{id}"), false)?;
        let path = Store::task_path(base, id);
        if action == "cancel" {
            ensure!(previous.is_object(), "下载任务不存在");
            store.cancel_task(base, &previous)?;
            return Ok(json!(true));
        }
        ensure!(
            action == "download"
                || matches!(action, "resume" | "retry" | "switch") && previous.is_object(),
            "下载操作无效或任务不存在"
        );
        ensure!(!store.installed(base, id), "组件已安装");
        let default = if sources(item).contains(&ctx.cfg.s("source")) {
            ctx.cfg.s("source")
        } else {
            "auto"
        };
        let source = a.name(
            "source",
            if action == "download" {
                default
            } else {
                previous.s("source")
            },
        );
        ensure!(
            ctx.cfg["source"] != "offline" && source != "offline",
            "已启用仅离线模式"
        );
        ensure!(sources(item).contains(&source), "此版本不支持所选来源");
        ensure!(
            source != "custom" || !ctx.cfg.s("mirror").is_empty(),
            "请配置自定义镜像"
        );
        let convert = store
            .conversion(item, source, ctx.cfg.s("mirror"))
            .is_some();
        let dependency = item["kind"] != "runtime" && !store.installed(base, "cpu");
        let items = if dependency {
            vec!["cpu", id]
        } else {
            vec![id]
        };
        let total = store.check_space(&ctx, &items, Some(source))?;
        let mut task = json!({"id":id,"source":source,"state":"running","convert":convert,"dependency":dependency,"phase":"正在连接","done":0,"total":total,"speed":0});
        save(&path, &task)?;
        let initial = task.clone();
        let engine = self.clone();
        let c = Cancel::new();
        *lock(&store.running) = Some((id.to_owned(), c.clone()));
        let id = id.to_owned();
        let source = source.to_owned();
        std::thread::spawn(move || {
            let store = &engine.runtime.models;
            let mut offset = 0;
            let mut install = |key: &str| -> Result<()> {
                task["phase"] = json!(if key == "cpu" {
                    "下载 CPU 环境"
                } else {
                    "正在下载"
                });
                let actual = if key == "cpu" && matches!(source.as_str(), "hf" | "mirror") {
                    "github"
                } else {
                    source.as_str()
                };
                engine.install_model(&ctx, key, json!({"source":actual}), &c, |mut v| {
                    if v["done"].is_number() {
                        v["done"] = json!(v.n("done", 0) + offset)
                    }
                    merge(&mut task, v);
                    save(&path, &task)
                })?;
                offset += download_size(&store.catalog[key]);
                Ok(())
            };
            let result = (|| -> Result<()> {
                if dependency {
                    install("cpu")?
                }
                install(&id)
            })();
            task["speed"] = json!(0);
            task["state"] = if result.is_ok() {
                json!("done")
            } else if c.reason() == 2 {
                json!("cancelled")
            } else if c.reason() != 0 {
                json!("paused")
            } else {
                json!("failed")
            };
            if task["state"] == "failed" {
                task["error"] = json!(format!("{:#}", result.unwrap_err()))
            }
            if task["state"] == "cancelled" {
                let _ = store.cancel_task(&ctx.base, &task);
            } else {
                let _ = save(&path, &task);
            }
            let mut running = lock(&store.running);
            drop(lease);
            drop(writer);
            running.take();
            drop(running);
            engine.refresh();
        });
        Ok(initial)
    }
}
