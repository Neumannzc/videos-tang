//! A receipt precedes publication. Recovery either finishes the same pair of
//! files or stops on a conflicting fingerprint. Never replace an existing movie.
use crate::{common::*, planning, review, studio};

fn export_spec(p: &V, f: &V, preview: bool) -> Result<V> {
    let spec = &p["spec"];
    let requested = spec.n("resolution", 1080);
    let (w, h) = (f.f("width", 0.), f.f("height", 0.));
    let scale = (if preview {
        requested.min(540)
    } else {
        requested
    }) as f64
        / w.min(h);
    let even = |d: f64| (d * scale / 2.).round() as i64 * 2;
    studio::settings(
        f,
        &json!({"width":even(w),"height":even(h),"device":spec["device"],
          "reuse":!preview && p["approved"]==f["revision"] && p["approval"].b("reuse")}),
    )
}
impl Engine {
    pub(crate) fn output_path(&self, a: &V, manifest: bool) -> Result<PathBuf> {
        let k = id(a.s("id"))?;
        let root = if a["kind"] == "preview" {
            "exports/审片"
        } else {
            "exports"
        };
        let ext = if manifest { ".sources.json" } else { ".mp4" };
        let rel = Path::new(a.field(if manifest { "manifest" } else { "relative" })?);
        ensure!(
            rel.parent() == Some(Path::new(root))
                && rel.to_string_lossy().ends_with(&format!(" · {k}{ext}")),
            "交付记录异常"
        );
        self.path(rel)
    }
    pub fn check_approval(&self, p: &V, f: &V, c: &Cancel) -> Result<()> {
        let a = &p["approval"];
        let preview = &p["preview"];
        ensure!(
            a["workspace"] == self.key
                && a["revision"] == f["revision"]
                && p["approved"] == f["revision"]
                && a["digest"] == planning::digest(f)?
                && a["preview"] == preview["hash"]
                && preview["revision"] == f["revision"],
            "请重新核对本版审片后批准"
        );
        let path = self.output_path(preview, false)?;
        ensure!(
            copy_hash(&path, None, c)? == preview.s("hash"),
            "审片文件已经变化，请重新审片确认"
        );
        Ok(())
    }
    fn source_map(&self, p: &V, f: &V, a: &V, s: &V) -> Result<String> {
        let mut clips = vec![];
        let observations = a["stats"]["firstVisibleFrames"]
            .as_object()
            .context("渲染器未返回可见帧检查结果")?;
        let mut check = review::visibility(p, f, &a["stats"])?;
        review::enforce(&check)?;
        check["fullDecode"] = json!(true);
        for i in f.arr("items") {
            if i.s("asset").is_empty() {
                continue;
            }
            let raw = self.any_asset(i.s("asset"))?;
            ensure!(raw["sha"] == i["sha"], "来源文件版本已变化");
            let frame = observations.get(i.s("id")).and_then(V::as_u64);
            let mut source = fields(&raw, &["title", "site", "url", "bvid", "page", "author"]);
            merge(
                &mut source,
                json!({"asset":raw["id"],"sha256":raw["sha"],"derivedFrom":raw["clip"]}),
            );
            clips.push(json!({"clip":i["id"],"track":i["track"],"kind":i["kind"],"startMs":i["start"],"durationMs":i["length"],
    "sourceInMs":i["offset"],"sourceOutMs":i.f("offset",0.)+studio::span(i),"reverse":i.b("reverse"),"speed":i["speed"],"endSpeed":i["endSpeed"],
    "frozen":i.b("freeze"),"visible":frame.is_some(),"firstVisibleFrame":frame,"source":source}));
        }
        let name = Path::new(a.s("relative"))
            .file_name()
            .context("输出路径无效")?
            .to_string_lossy();
        let value = json!({"schema":1,"version":VERSION,"production":p["id"],"film":f["id"],"name":f["name"],"revision":f["revision"],"digest":planning::digest(f)?,
   "file":name,"sha256":a["hash"],"bytes":a["bytes"],"media":a["media"],"encoder":a["encoder"],"engine":a["engine"],"settings":s,
   "reviewHash":p["approval"]["preview"],"quality":a["quality"],"reviewQuality":p["preview"]["quality"],
   "expectedIssues":p["expectedIssues"],"captionsPending":p["captionReview"],"history":p["changes"],"cuts":review::cuts(p),"reviewDecisions":p.arr("decisions").iter().map(|d|fields(d,&["clip","query","reason","chosen","feedback","reused"])).collect::<Vec<_>>(),"verification":check,"clips":clips});
        Ok(serde_json::to_string_pretty(&value)? + "\n")
    }
    fn finish_delivery(&self, receipt: &V, stage: &Path, reused: bool) -> Result<V> {
        let a = &receipt["artifact"];
        let path = self.output_path(a, false)?;
        if let Some(bytes) = receipt["manifest"].as_str() {
            let manifest = self.output_path(a, true)?;
            if manifest.try_exists()? {
                ensure!(
                    open_regular(&manifest)?.metadata()?.len() == bytes.len() as u64
                        && hash_file(&manifest)? == sha(bytes),
                    "来源表内容已变化，保留原文件"
                );
            } else {
                let pending = stage.join("sources.json");
                atomic(&pending, bytes.as_bytes())?;
                interrupt_at("manifest");
                publish(&pending, &manifest)?;
            }
        }
        self.verify()?;
        ensure!(
            lock(&self.db).execute(
                "UPDATE production_artifacts SET ready=1 WHERE id=?",
                [a.s("id")]
            )? == 1,
            "交付凭据丢失"
        );
        Ok(
            json!({"artifact":a,"path":path,"name":path.file_name().unwrap_or_default().to_string_lossy(),"film":a["film"],"stats":a["stats"],
   "reused":reused,"message":format!("{} · 已完整核验 · 工程版本 {}",a.s("encoder"),a.n("revision",0))}),
        )
    }
    // Older previews have movie hashes but no visibility pass. On explicit
    // refresh, measure the original bytes, and derive the layer coverage from
    // the *same* saved timeline. No replacement movie or approval is issued.
    fn recheck_preview(&self, p: &V, f: &V, row: &V, dir: &Path, c: &Cancel) -> Result<V> {
        let prior = &row["artifact"];
        let path = self.output_path(prior, false)?;
        let mut spec = export_spec(p, f, true)?;
        for k in ["width", "height", "fps"] {
            ensure!(
                spec[k] == row["settings"][k],
                "旧审片参数已变化，请在新工程版本上审片"
            );
        }
        spec["recordVisibility"] = json!(true);
        let mut measured = self.render(f, &spec, dir, true, c)?;
        ensure!(
            measured.stats["frames"] == prior["stats"]["frames"],
            "旧审片长度与当前工程不符"
        );
        measured.file = path;
        measured.media = prior["media"].clone();
        let mut quality = self.inspect_render(p, f, &measured, c)?;
        quality["legacyRefresh"] = json!(true);
        ensure!(
            copy_hash(&measured.file, None, c)? == prior.s("hash"),
            "补检期间审片文件发生变化"
        );
        let mut updated = row.clone();
        updated["artifact"]["visibility"] = review::visibility(p, f, &measured.stats)?;
        updated["artifact"]["quality"] = quality;
        updated["artifact"]["stats"]["firstVisibleFrames"] =
            measured.stats["firstVisibleFrames"].take();
        updated["cuts"] = json!(review::cuts(p));
        Ok(updated)
    }
    pub fn deliver(&self, p: &mut V, f: &V, kind: &str, c: &Cancel) -> Result<V> {
        let preview = kind == "preview";
        let k = id(p.s("id"))?.to_string();
        let rev = f.n("revision", 0);
        self.reviewed(p, rev)?;
        let folder = if preview { "exports/审片" } else { "exports" };
        let parent = self.path(folder)?;
        let tmp = Stage::tracked(&parent, &self.key)?;
        let digest = planning::digest(f)?;
        let s = export_spec(p, f, preview)?;
        let existing = self.list(
            "SELECT data FROM production_artifacts WHERE production=? AND kind=? AND revision=?",
            params![k, kind, rev],
        )?;
        if let Some(row) = existing.first() {
            let a = &row["artifact"];
            ensure!(
                row["digest"] == digest
                    && a["revision"] == rev
                    && a["film"] == f["id"]
                    && a["kind"] == kind,
                "已发布的版本与当前工程不符"
            );
            let path = self.output_path(a, false)?;
            if path.try_exists()? {
                ensure!(
                    copy_hash(&path, None, c)? == a.s("hash"),
                    "已发布文件内容变化，拒绝覆盖"
                );
                let updated = if preview && !a["quality"].is_object() {
                    Some(self.recheck_preview(p, f, row, &tmp.0, c)?)
                } else {
                    None
                };
                let _lock = lock(&self.edit);
                self.reviewed(p, rev)?;
                c.check()?;
                if !preview {
                    review::enforce(&review::visibility(p, f, &a["stats"])?)?;
                }
                if let Some(record) = updated {
                    self.verify()?;
                    ensure!(lock(&self.db).execute(
                        "UPDATE production_artifacts SET data=? WHERE id=? AND revision=? AND kind='preview'",
                        params![record.to_string(),a.s("id"),rev]
                    )?==1, "审片记录已变化");
                    return self.finish_delivery(&record, &tmp.0, true);
                }
                return self.finish_delivery(row, &tmp.0, true);
            }
        }
        let mut render_spec = s.clone();
        render_spec["recordVisibility"] = json!(true);
        let rendered = self.render(f, &render_spec, &tmp.0, preview, c)?;
        self.phase(p, "verify", if preview { 74 } else { 96 }, c)?;
        let quality = self.inspect_render(p, f, &rendered, c)?;
        let hash = copy_hash(&rendered.file, None, c)?;
        let bytes = fs::metadata(&rendered.file)?.len();
        if !preview && p["spec"]["delivery"] != "export" {
            self.check_approval(p, f, c)?;
        }
        let _lock = lock(&self.edit);
        self.reviewed(p, rev)?;
        c.check()?;
        let key = uid();
        let base = format!("{folder}/{} · v{rev} · {key}", filename(f.s("name")));
        let mut a = json!({"id":key,"film":f["id"],"revision":rev,"kind":kind,"relative":format!("{base}.mp4"),"media":rendered.media,"encoder":rendered.encoder,
   "engine":rendered.engine,"hash":hash,"bytes":bytes,"created":now(),"stats":rendered.stats,"verified":true});
        crate::workflow::clear(&mut a["stats"], &["captionBounds"]);
        a["quality"] = quality;
        a["visibility"] = review::visibility(p, f, &a["stats"])?;
        if !preview {
            a["manifest"] = json!(format!("{base}.sources.json"));
        }
        let manifest = if preview {
            None
        } else {
            Some(self.source_map(p, f, &a, &s)?)
        };
        let receipt = json!({"artifact":a,"digest":digest,"settings":s,"manifest":manifest,"cuts":review::cuts(p)});
        self.verify()?;
        c.check()?;
        lock(&self.db).execute(
            "INSERT OR REPLACE INTO production_artifacts VALUES(?,?,?,?,?,0)",
            params![key, k, kind, rev, receipt.to_string()],
        )?;
        let target = self.output_path(&a, false)?;
        if !preview {
            interrupt_at("receipt");
        }
        publish(&rendered.file, &target)?;
        if !preview {
            interrupt_at("published");
        }
        // Cancellation after this point must not split an already published pair.
        self.finish_delivery(&receipt, &tmp.0, false)
    }
}
