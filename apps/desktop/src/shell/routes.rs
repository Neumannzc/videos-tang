use super::*;
use files::{choose, folder, Choose};
const MEDIA:&str="video/* audio/* image/* mp4 m4v webm mov mkv avi ts mts flv wmv mpg mpeg m2ts ogv mp3 m4a ogg opus wav flac aac png jpg jpeg webp bmp avif";
fn expose(location: &V) -> Result<()> {
    let entry = location["dir"]
        .as_str()
        .or_else(|| location["file"].as_str())
        .context("文件位置无效")?;
    let mut path = PathBuf::from(entry);
    ensure!(path.is_absolute() && path.exists(), "文件已移走");
    if !path.is_dir() {
        path = path.parent().context("无父目录")?.into();
    }
    // Opening only the container prevents a file manager from executing a file.
    launch(path.into_os_string())
}
fn launch(arg: std::ffi::OsString) -> Result<()> {
    let mut child = Command::new("/usr/bin/xdg-open")
        .arg(arg)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
impl Desk {
    pub(super) fn route(&self, w: &Window, method: &str, mut a: V) -> Result<V> {
        ensure!(tang_protocol::DESKTOP.contains(&method), "无效桌面命令");
        ensure!(a.is_object() && a.get("session").is_none(), "参数格式无效");
        match method {
            "snapshot" => return self.snapshot(w, &a),
            "window" => {
                match get(&a, "action") {
                    "minimize" => w.minimize()?,
                    "maximize" => {
                        if w.is_maximized()? {
                            w.unmaximize()?
                        } else {
                            w.maximize()?
                        }
                    }
                    "close" | "interrupt" => self.begin_exit(w.clone(), a["action"] == "interrupt"),
                    "zoomIn" | "zoomOut" | "reset" => {
                        let mut z = lock(&self.zoom);
                        *z = match get(&a, "action") {
                            "zoomIn" => (*z + 0.1).min(1.4),
                            "zoomOut" => (*z - 0.1).max(0.75),
                            _ => 1.,
                        };
                        w.set_zoom(*z)?;
                    }
                    _ => bail!("窗口操作无效"),
                }
                return Ok(V::Null);
            }
            "window.flushed" => {
                let close = lock(&self.exit)
                    .take_if(|(k, _)| *k == a["token"])
                    .context("保存确认已过期")?;
                if a["ok"] == true {
                    if close.1 {
                        if let Ok(c) = self.client() {
                            if let Err(err) = c.call("shutdown", json!({"interrupt":true})) {
                                notify(w, "resume", V::Null);
                                return Err(err);
                            }
                        }
                    }
                    w.destroy()?;
                } else {
                    notify(w, "resume", V::Null);
                    notify(w, "warning", json!("请先停止录音并保存工程"));
                }
                return Ok(V::Null);
            }
            "prefs" => {
                for (key, min, max) in [("dockSize", 28, 76), ("dockMagnification", 100, 160)] {
                    if let Some(value) = a.get(key) {
                        ensure!(
                            value.as_u64().is_some_and(|n| (min..=max).contains(&n)),
                            "程序坞大小超出范围"
                        );
                    }
                }
                if a.get("dockPosition").is_some() {
                    ensure!(
                        matches!(get(&a, "dockPosition"), "left" | "bottom" | "right"),
                        "程序坞位置无效"
                    );
                }
                if a.get("titleBarAction").is_some() {
                    ensure!(
                        matches!(get(&a, "titleBarAction"), "fill" | "minimize" | "none"),
                        "标题栏操作无效"
                    );
                }
                if let Some(order) = a.get("dockOrder") {
                    let items = order.as_array().context("程序坞图标顺序无效")?;
                    ensure!(
                        items.len() <= 24
                            && items
                                .iter()
                                .all(|id| id.as_str().is_some_and(|s| (1..=24).contains(&s.len())
                                    && s.bytes().all(|b| b.is_ascii_lowercase()))),
                        "程序坞图标顺序无效"
                    );
                }
                for k in ["category", "sub"] {
                    if let Some(v) = a.get(k) {
                        let v = v.as_str().context("分类无效")?;
                        ensure!(
                            v.chars().count() <= 48 && !v.contains(['\\', '/', '\0']),
                            "分类包含非法字符或过长"
                        );
                    }
                }
                let p = self.update(|v| {
                    if matches!(get(&a, "theme"), "system" | "light" | "dark") {
                        v["theme"] = a["theme"].clone();
                    }
                    for k in [
                        "confirmAI",
                        "shortcuts",
                        "desktopComposer",
                        "wallpaperClick",
                        "dockAutoHide",
                        "dockIndicators",
                    ] {
                        if a[k].is_boolean() {
                            v[k] = a[k].clone();
                        }
                    }
                    for k in [
                        "dockSize",
                        "dockMagnification",
                        "dockPosition",
                        "titleBarAction",
                        "dockOrder",
                    ] {
                        if let Some(value) = a.get(k) {
                            v[k] = value.clone();
                        }
                    }
                    for k in ["category", "sub"] {
                        if let Some(s) = a[k].as_str() {
                            v[k] = json!(s.trim());
                        }
                    }
                    if a.get("lastProject").is_some() {
                        v["lastProject"] = if valid_id(get(&a, "lastProject")) {
                            a["lastProject"].clone()
                        } else {
                            V::Null
                        };
                    }
                })?;
                notify(w, "prefs", p.clone());
                return Ok(p);
            }
            "workspace" => {
                let op = get(&a, "op");
                let p = lock(&self.prefs).clone();
                let mut upgrade = V::Null;
                let root = match op {
                    "upgrade" => {
                        let source = if a["fromSaved"] == true {
                            ensure!(
                                self.client().is_err() && legacy_format(&p).is_some(),
                                "旧工作区已变更，请重新选择目录"
                            );
                            PathBuf::from(p["workspace"].as_str().context("尚无工作区记录")?)
                        } else {
                            let Some(source) = folder(w, "选择已关闭的旧工作区（格式 2 或 3）")?
                            else {
                                return Ok(V::Null);
                            };
                            source
                        };
                        let chat = a["withChat"] == true;
                        let Some(dest) = folder(
                            w,
                            if chat {
                                "选择新副本的上级目录，将包含本机只读会话文本"
                            } else {
                                "选择新副本的上级目录，不含会话文本"
                            },
                        )?
                        else {
                            return Ok(V::Null);
                        };
                        upgrade = tang_protocol::upgrade_copy(&source, &dest, chat)?;
                        PathBuf::from(upgrade["path"].as_str().context("缺少导入路径")?)
                    }
                    "suggested" => self.suggested.clone(),
                    "reopen" => PathBuf::from(p["workspace"].as_str().context("尚无工作区记录")?),
                    "restore" | "" | "choose" => {
                        let Some(root) = folder(
                            w,
                            if op == "restore" {
                                "打开包含 .tang-workspace 的备份目录"
                            } else {
                                "选择素材库的上级目录"
                            },
                        )?
                        else {
                            return Ok(V::Null);
                        };
                        root
                    }
                    _ => bail!("工作区操作无效"),
                };
                {
                    let mut guard = lock(&self.initial);
                    *guard = false;
                    let init = !matches!(op, "restore" | "reopen" | "upgrade")
                        && !root.join(".tang-workspace/index.sqlite").is_file();
                    self.bind(
                        &root,
                        init,
                        if op == "reopen" {
                            p["workspaceId"].as_str()
                        } else {
                            upgrade["workspace"].as_str()
                        },
                    )?;
                }
                let mut snapshot = self.snapshot(w, &json!({}))?;
                if !upgrade.is_null() {
                    snapshot["upgrade"] = upgrade;
                }
                return Ok(snapshot);
            }
            "events" => {
                let c = self.client()?;
                return c.call(method, a.clone()).or_else(|_| {
                    self.reconnect(&c)?;
                    c.call(method, a)
                });
            }
            "studio.importSubs" | "studio.saveSubs" => return files::subtitles(w, method, &a),
            "studio.microphone" => {
                *lock(&self.microphone) = Some(Instant::now());
                return Ok(json!(true));
            }
            _ => {}
        }
        let c = self.client()?;
        match method {
            "openPending" => {
                let items = std::mem::take(&mut *lock(&self.files));
                if items.is_empty() {
                    return Ok(json!([]));
                }
                return c.call("import", json!({"files":items})).inspect_err(|_| {
                    lock(&self.files).extend(items);
                });
            }
            "import" => {
                let files = choose(w, "选择本地素材", Choose::Many, MEDIA)?;
                if files.is_empty() {
                    return Ok(json!([]));
                }
                ensure!(
                    files.iter().all(|f| files::media_file(f)),
                    "请选择视频、音频或图片"
                );
                a = json!({"files":files,"category":a["category"],"project":a["project"]})
            }
            "folder" => {
                let render = a["kind"] == "render";
                let Some(dir) = folder(
                    w,
                    if render {
                        "选择成片保存目录"
                    } else {
                        "仅另存到此目录"
                    },
                )?
                else {
                    return Ok(V::Null);
                };
                let mut list = lock(&self.destinations);
                list.retain(|v| v.at.elapsed().as_secs() < 3600);
                list.push(Destination {
                    path: dir.clone(),
                    at: Instant::now(),
                    scope: self.nonce(),
                    render,
                });
                return Ok(json!(dir));
            }
            "download" | "studio.render" | "studio.exchange" => {
                if !get(&a, "folder").is_empty() {
                    let scope = self.nonce();
                    ensure!(
                        lock(&self.destinations)
                            .iter()
                            .any(|v| v.render == (method != "download")
                                && v.at.elapsed().as_secs() < 3600
                                && v.scope == scope
                                && json!(v.path) == a["folder"]),
                        "请重新选择目标位置"
                    );
                }
            }
            "backup" | "studio.pack" | "studio.unpack" => {
                let Some(path) = folder(
                    w,
                    match method {
                        "backup" => "保存工作区副本",
                        "studio.pack" => "选择工程包保存位置",
                        _ => "选择 .tangproject 工程包目录",
                    },
                )?
                else {
                    return Ok(V::Null);
                };
                a = json!({"id":a["id"],"folder":path,"includeExports":a["includeExports"]!=false})
            }
            "legacy" => {
                a = if a["choose"] == true {
                    let Some(path) = folder(w, "选择旧版工作区的上级目录")? else {
                        return Ok(V::Null);
                    };
                    json!({"root":path})
                } else {
                    json!({})
                }
            }
            "reconnect" => {
                let Some(path) = choose(w, "选择与失效素材相同的文件", Choose::File, MEDIA)?.pop()
                else {
                    return Ok(json!(false));
                };
                c.call(method, json!({"file":path,"id":a["id"]}))?;
                return Ok(json!(true));
            }
            "reveal" => {
                expose(&c.call("location", a)?)?;
                return Ok(V::Null);
            }
            "external" => {
                let u = tauri::Url::parse(get(&a, "url"))?;
                ensure!(
                    u.scheme() == "https" && u.username().is_empty() && u.password().is_none(),
                    "仅可打开 HTTPS 作品链接"
                );
                let rows = c.call("inspect", json!({"links":[u.as_str()]}))?;
                ensure!(rows[0]["site"].is_string(), "不支持的作品链接");
                launch(u.as_str().into())?;
                return Ok(V::Null);
            }
            "models.keys" => {
                let preset = tang_protocol::provider_presets()
                    .iter()
                    .find(|p| p["id"] == a["id"])
                    .context("未知服务商")?;
                let url = preset["keys"]
                    .as_str()
                    .context("此服务商未提供密钥申请地址")?;
                ensure!(url.starts_with("https://"), "无效的密钥申请地址");
                launch(url.into())?;
                return Ok(V::Null);
            }
            "models.importKey" | "models" | "models.discover" | "pi.test" => {
                if method == "models.importKey" && a["release"].is_string() {
                    // A delayed cleanup must never discard a newer import.
                    lock(&self.imported_key).take_if(|k| k.token == a["release"]);
                    return Ok(V::Null);
                }
                if method == "models.importKey" || (method == "models" && a["keyFile"] == true) {
                    let Some(file) =
                        choose(w, "选择仅含服务商密钥的纯文本文件", Choose::File, "key")?.pop()
                    else {
                        return Ok(V::Null);
                    };
                    let content = String::from_utf8(files::read(&file, 4096)?)?;
                    ensure!(!content.trim().is_empty(), "密钥文件为空");
                    if method == "models.importKey" {
                        let token = uid();
                        *lock(&self.imported_key) = Some(ImportedKey {
                            token: token.clone(),
                            workspace: c.workspace.clone(),
                            url: get(&a, "baseUrl").into(),
                            api: get(&a, "api").into(),
                            secret: content.trim().into(),
                            at: Instant::now(),
                        });
                        return Ok(json!(token));
                    }
                    a["key"] = json!(content.trim());
                } else if !get(&a, "keyToken").is_empty() {
                    let pending = lock(&self.imported_key);
                    let key = pending
                        .as_ref()
                        .filter(|k| {
                            k.token == a["keyToken"]
                                && k.workspace == c.workspace
                                && k.url == a["baseUrl"]
                                && k.api == a["api"]
                                && k.at.elapsed() < Duration::from_secs(900)
                        })
                        .context("文件密钥已失效，请重新导入")?;
                    a["key"] = json!(key.secret);
                }
            }
            "pi.send" => a["confirmAI"] = lock(&self.prefs)["confirmAI"].clone(),
            "runtime.configure" => {
                if a["action"] == "external" {
                    let Some(dir) = folder(w, "选择包含 ffmpeg 和 ffprobe 的可信目录")?
                    else {
                        return Ok(V::Null);
                    };
                    a = json!({"action":"external","folder":dir});
                } else {
                    a = json!({"action":a["action"]});
                }
            }
            "runtime.model.import" => {
                let path = if a["directory"] == true {
                    folder(w, "选择含完整权重或推理库的目录")?
                } else {
                    choose(
                        w,
                        "选择独立组件包或模型文件",
                        Choose::File,
                        "tangmodel onnx bz2",
                    )?
                    .pop()
                };
                let Some(path) = path else { return Ok(V::Null) };
                a = json!({"id":a["id"],"path":path});
            }
            "runtime.model.storage" => {
                a.as_object_mut().unwrap().remove("folder");
                if a["action"] == "directory" {
                    let Some(path) = folder(w, "选择模型存储位置")? else {
                        return Ok(V::Null);
                    };
                    a = json!({"action":"directory","folder":path});
                }
            }
            "runtime.install" => {
                let kit = if a["offline"] == true {
                    let Some(file) =
                        choose(w, "选择棠剪离线组件包", Choose::File, "tangkit")?.pop()
                    else {
                        return Ok(V::Null);
                    };
                    Some(file)
                } else {
                    None
                };
                a = json!({"parts":a["parts"],"enable":a["enable"],"online":a["online"]==true&&kit.is_none(),"kit":kit});
            }
            "inspect" => ensure!(
                a["links"].as_array().is_some_and(|r| r.len() <= 50),
                "一次最多识别 50 条链接"
            ),
            "studio.scrub" | "studio.monitor" | "studio.transcript" | "studio.previews" => {
                a["window"] = json!(self.nonce());
            }
            "studio.record" => {
                let f = lock(&self.recordings)
                    .remove(get(&a, "token"))
                    .context("录音授权已过期")?;
                f.audio.finish()?;
                let mut input = json!({"path":f.audio.path});
                if let (Some(reference), Some(ms)) = (&f.reference, a["leadMs"].as_u64()) {
                    if ms <= 8000 && reference.finish().is_ok() {
                        input["reference"] = json!(reference.path);
                        input["leadMs"] = json!(ms);
                    }
                }
                return c.call(method, input);
            }
            "video.create_video"
            | "video.production_status"
            | "video.list_productions"
            | "video.control_video"
            | "video.edit_video"
            | "video.semantic_search"
            | "video.info"
            | "studio.list"
            | "studio.open"
            | "studio.create"
            | "studio.save"
            | "studio.copy"
            | "studio.history"
            | "studio.archive"
            | "studio.sound"
            | "studio.gpu"
            | "studio.batch"
            | "studio.plan"
            | "studio.search"
            | "studio.cards"
            | "studio.insight"
            | "studio.clear"
            | "runtime.hardware"
            | "runtime.models"
            | "runtime.model.download"
            | "runtime.model.activate"
            | "runtime.model.remove"
            | "runtime.model.control"
            | "runtime.model.benchmark"
            | "runtime.source"
            | "runtime.detect"
            | "runtime.cancel"
            | "bili.login"
            | "bili.logout"
            | "bili.cancel"
            | "bili.status"
            | "pi.start"
            | "pi.stop"
            | "pi.select"
            | "pi.approve"
            | "pi.collect"
            | "wave"
            | "edit"
            | "discard"
            | "proxy"
            | "jobs.cancel"
            | "jobs.retry"
            | "source.step"
            | "review.compare"
            | "clip.check"
            | "catalog.page"
            | "catalog.detail"
            | "jobs.clear"
            | "asset"
            | "project"
            | "cache.clear"
            | "migration"
            | "scan"
            | "storage.usage"
            | "trash.purge" => {}
            _ => bail!("无效桌面命令"),
        }
        ensure!(self.client()?.workspace == c.workspace, "工作区已切换");
        c.call(method, a)
    }
}
