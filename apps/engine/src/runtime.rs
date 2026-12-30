//! Native component store. A single atomic pointer switches only after a new
//! generation passes the same tests as the user-facing full health check.
use crate::{
    common::*,
    process::{capture, isolated, pipe},
    vault,
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{Read, Seek, SeekFrom, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    process::Command,
};
const PARTS: [&str; 4] = ["python", "media", "base", "bili"];
const SPEC: &str = include_str!("../../../packaging/native/parts.json");
pub fn resources() -> Result<PathBuf> {
    let root = std::env::current_exe()?.with_file_name("resources");
    if root.is_dir() {
        return Ok(root.canonicalize()?);
    }
    if let Some(r) = std::env::var_os("TANG_RESOURCES") {
        let r = PathBuf::from(r);
        ensure!(r.is_absolute(), "资源目录无效");
        return Ok(r);
    }
    bail!("缺少资源目录，请重新安装或使用原生构建脚本")
}
fn tree(path: &Path, c: &Cancel) -> Result<String> {
    let mut rows = BTreeMap::new();
    for e in walkdir::WalkDir::new(path).follow_links(false) {
        let e = e?;
        ensure!(!e.file_type().is_symlink(), "组件包含链接");
        if e.file_type().is_file() {
            let k = e.path().strip_prefix(path)?.to_string_lossy().into_owned();
            rows.insert(k, copy_hash(e.path(), None, c)?);
        }
    }
    Ok(sha(serde_json::to_vec(&rows)?))
}
fn registry(dir: &Path) -> Result<V> {
    let path = dir.join("active.json");
    if !path.try_exists()? {
        return Ok(json!({"source":"offline","bili":false,"dirs":{},"checks":{}}));
    }
    let v = read_json(&path)?;
    ensure!(
        v["dirs"].is_object()
            && v["checks"].is_object()
            && v["bili"].is_boolean()
            && matches!(v.s("source"), "cn" | "official" | "offline"),
        "组件记录不完整"
    );
    for p in ["versions", "previous"] {
        ensure!(v[p].is_null() || v[p].is_object(), "组件记录无效")
    }
    Ok(v)
}
fn store_lock(dir: &Path, name: &str) -> Result<File> {
    Ok(File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(dir.join(name))?)
}
fn generation(dir: &Path) -> Result<V> {
    let m = fs::symlink_metadata(dir)?;
    ensure!(m.is_dir(), "组件目录异常");
    Ok(
        json!({"name":dir.file_name().unwrap_or_default().to_string_lossy(),"device":m.dev(),"inode":m.ino()}),
    )
}
/// Only collect our registered generations, when no other engine may still
/// hold a reference. Leave user files and unrecognised directories alone.
fn collect_old(dir: &Path, v: &V) -> Result<()> {
    let mut live = Vec::new();
    for section in [&v["dirs"], &v["previous"]["dirs"]] {
        for p in PARTS {
            if let Some(k) = section[p].as_str() {
                live.push(k.to_owned())
            }
        }
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !entry.file_type()?.is_dir()
            || live.contains(&name)
            || !PARTS
                .iter()
                .any(|p| name.strip_prefix(&format!("{p}-")).is_some_and(valid_id))
        {
            continue;
        }
        let path = entry.path();
        if let Ok(marker) = read_json(&path.join(".tang-generation")) {
            if marker == generation(&path)? {
                fs::remove_dir_all(path)?;
            }
        }
    }
    Ok(())
}
pub struct Runtime {
    _lease: File,
    notice: String,
    pub resources: PathBuf,
    dir: PathBuf,
    spec: V,
    config: Mutex<V>,
    working: Mutex<Option<Cancel>>,
    errors: Mutex<BTreeMap<String, String>>,
    pub models: crate::local_models::Store,
}
struct Working<'a>(&'a Runtime, Cancel);
impl Drop for Working<'_> {
    fn drop(&mut self) {
        lock(&self.0.working).take();
    }
}
impl Runtime {
    pub fn new() -> Result<Self> {
        let dir = vault::data_dir()?.join("components");
        mkdir(&dir)?;
        let spec: V = serde_json::from_str(SPEC)?;
        let resources = resources()?;
        let control = store_lock(&dir, ".lock")?;
        let lease = store_lock(&dir, ".readers")?;
        let mut can_repair = control.try_lock().is_ok();
        let mut notice = String::new();
        let config = match registry(&dir) {
            Ok(v) => v,
            Err(_) => {
                if !can_repair {
                    control.lock()?;
                    can_repair = true;
                }
                if let Ok(v) = registry(&dir) {
                    v
                } else {
                    let backup = dir.join(format!("active-damaged-{}.json", uid()));
                    let current = dir.join("active.json");
                    open_regular(&current)?;
                    publish(&current, &backup)?;
                    notice = format!(
                        "组件记录损坏，原记录已保留在 {}。请重新检测运行环境。",
                        backup.display()
                    );
                    registry(&dir)?
                }
            }
        };
        if can_repair
            && notice.is_empty()
            && config["dirs"].as_object().is_some_and(|o| !o.is_empty())
            && lease.try_lock().is_ok()
        {
            let _ = collect_old(&dir, &config);
        }
        lease.lock_shared()?;
        drop(control);
        Ok(Self {
            _lease: lease,
            notice,
            dir,
            resources,
            spec,
            config: Mutex::new(config),
            working: Mutex::new(None),
            errors: Mutex::new(BTreeMap::new()),
            models: crate::local_models::Store::new()?,
        })
    }
    fn sync(&self) -> Result<()> {
        let mut cfg = lock(&self.config);
        let fresh = registry(&self.dir).context("组件记录异常，请重启并检测运行环境")?;
        if *cfg != fresh {
            *cfg = fresh;
            lock(&self.errors).clear();
        }
        Ok(())
    }
    pub fn bili(&self) -> bool {
        self.sync().is_ok() && lock(&self.config).b("bili")
    }
    pub fn busy(&self) -> bool {
        lock(&self.working).is_some() || self.models.busy()
    }
    pub fn cancel(&self) {
        if let Some(c) = lock(&self.working).as_ref() {
            c.stop(2)
        }
    }
    fn begin(&self) -> Result<Working<'_>> {
        let mut w = lock(&self.working);
        ensure!(w.is_none(), "运行环境忙，请等待当前操作结束");
        let c = Cancel::new();
        *w = Some(c.clone());
        Ok(Working(self, c))
    }
    fn credentials(&self) -> Option<V> {
        vault::get("platform:bili")
            .and_then(|s| parse(s).ok())
            .filter(V::is_object)
    }
    pub fn logged(&self) -> bool {
        self.bili() && self.credentials().is_some()
    }
    pub fn temporary(&self) -> bool {
        self.logged() && vault::transient("platform:bili")
    }
    fn part(&self, p: &str) -> &V {
        &self.spec["items"][p]
    }
    fn file(&self) -> PathBuf {
        self.resources.join("runtime.tangkit")
    }
    fn installed(&self, v: &V, p: &str) -> Result<PathBuf> {
        let name = v["dirs"].field(p)?;
        ensure!(
            name.starts_with(&format!("{p}-")) && valid_id(&name[p.len() + 1..]),
            "组件索引异常"
        );
        ensure!(
            v["versions"].s(p) == self.part(p).s("sha256"),
            "组件版本已过期"
        );
        let dir = inside(&self.dir, name)?;
        ensure!(dir.is_dir(), "组件文件夹缺失");
        Ok(dir)
    }
    pub fn available(&self, p: &str) -> bool {
        self.models.active(p).is_some()
    }
    fn media_path(&self, v: &V) -> Result<PathBuf> {
        if let Some(p) = v["external"].as_str().map(PathBuf::from) {
            if external_version(&p).is_ok_and(|d| v["externalVersion"] == d) {
                return Ok(p);
            }
        }
        self.installed(v, "media")
    }
    pub fn media_signature(&self) -> String {
        let cfg = lock(&self.config);
        if let Some(dir) = cfg["external"].as_str() {
            if external_version(Path::new(dir)).is_ok_and(|meta| cfg["externalVersion"] == meta) {
                return sha(cfg["externalVersion"].to_string());
            }
        }
        self.part("media").s("sha256").to_owned()
    }
    pub fn state(&self) -> V {
        let notice = self
            .sync()
            .err()
            .map(|e| e.to_string())
            .unwrap_or_else(|| self.notice.clone());
        let cfg = lock(&self.config).clone();
        let errors = lock(&self.errors).clone();
        let health=PARTS.iter().map(|&p|{
   let name=match p{"python"=>"采集环境","base"=>"公开作品下载","media"=>"FFmpeg",_=>"B 站"};
   let installed=if p=="media"{self.media_path(&cfg).ok()}else{self.installed(&cfg,p).ok()};
   let packed=self.file().is_file();
   let (state,info)=if p=="bili"&&!cfg.b("bili"){("off","按需启用")}else if let Some(e)=errors.get(p){("error",e.as_str())}
     else if installed.is_some(){("ok","已就绪")}else if packed{("ok","已随包提供，首次使用时启用")}
     else{("error","缺少组件包")};
   let version=match p{"base"=>self.spec["online"]["yt-dlp"].s("version"),"bili"=>self.spec["online"]["bilibili-cli"].s("version"),
    "python"=>"3.12.16",_=>if cfg["external"].is_null(){"8.0.1"}else{"自选"}};
   json!({"part":p,"name":name,"state":state,"info":info,"path":installed,"version":version,"bytes":self.part(p)["bytes"],"packed":packed})
  }).collect::<Vec<_>>();
        json!({"local":{"vision":self.models.active("vision"),"voice":self.models.active("voice")},"health":health,"notice":notice,"source":cfg.name("source","offline"),"bili":cfg.b("bili"),"kitSize":self.spec["size"],
   "previous":cfg["previous"].is_object(),"location":self.dir,"external":cfg["external"],"busy":if self.busy(){"正在处理"}else{""}})
    }
    fn exclusive(&self) -> Result<File> {
        let f = store_lock(&self.dir, ".lock")?;
        f.lock()?;
        self.sync()?;
        Ok(f)
    }
    fn commit(&self, mut v: V, prev: &V) -> Result<()> {
        if prev["dirs"].as_object().is_some_and(|o| !o.is_empty()) {
            v["previous"] = fields(
                prev,
                &[
                    "dirs",
                    "checks",
                    "versions",
                    "bili",
                    "external",
                    "externalVersion",
                ],
            );
        }
        save(&self.dir.join("active.json"), &v)?;
        *lock(&self.config) = v;
        Ok(())
    }
    fn unpack(&self, p: &str, kit: &Path, target: &Path, c: &Cancel) -> Result<()> {
        let part = self.part(p);
        let len = part.n("bytes", 0) as u64;
        ensure!(
            len > 0 && free(&self.dir) > part.n("size", 0) as u64 + 8388608,
            "请检查组件名称及剩余磁盘空间"
        );
        let mut f = open_regular(kit).with_context(|| format!("请先导入 {p} 离线组件包"))?;
        let offset = part.n("offset", 0) as u64;
        f.seek(SeekFrom::Start(offset))?;
        let mut compressed = Read::by_ref(&mut f).take(len);
        let mut hash = Sha256::new();
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            c.check()?;
            let n = compressed.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        ensure!(
            tang_protocol::hex(&hash.finalize()) == part.s("sha256"),
            "{p} 组件校验失败，保留原版本"
        );
        f.seek(SeekFrom::Start(offset))?;
        mkdir(target)?;
        save(&target.join(".tang-generation"), &generation(target)?)?;
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(f.take(len)));
        let mut total = 0;
        for entry in tar.entries()? {
            let mut ent = entry?;
            c.check()?;
            let rel = ent.path()?.into_owned();
            let path = inside(target, &rel)?;
            if ent.header().entry_type().is_dir() {
                mkdir(&path)?;
                continue;
            }
            ensure!(ent.header().entry_type().is_file(), "组件包包含非法文件");
            total += ent.size();
            ensure!(total <= part.n("size", 0) as u64, "解压大小超过清单");
            let mode = if ent.header().mode()? & 0o111 != 0 {
                0o700
            } else {
                0o600
            };
            mkdir(path.parent().unwrap())?;
            let mut out = File::options()
                .write(true)
                .create_new(true)
                .mode(mode)
                .open(path)?;
            loop {
                c.check()?;
                let n = ent.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?
            }
        }
        ensure!(total == part.n("size", 0) as u64, "组件文件长度不符");
        Ok(())
    }
    pub fn require(&self, p: &str, c: &Cancel) -> Result<PathBuf> {
        ensure!(PARTS.contains(&p), "未知组件");
        self.sync()?;
        if let Ok(path) = self.installed(&lock(&self.config), p) {
            return Ok(path);
        }
        self.install(&[p], &json!({}), c, false)?;
        self.installed(&lock(&self.config), p)
    }
    fn install(&self, parts: &[&str], a: &V, c: &Cancel, force: bool) -> Result<()> {
        let _exclusive = self.exclusive()?;
        let old = lock(&self.config).clone();
        let mut v = old.clone();
        let mut requested = parts.to_vec();
        ensure!(
            !requested.is_empty() && requested.iter().all(|p| PARTS.contains(p)),
            "组件列表为空或无效"
        );
        ensure!(
            !a.b("online") || matches!(v.s("source"), "cn" | "official") && a["kit"].is_null(),
            "当前使用离线模式或所选组件仅支持离线导入"
        );
        if requested.contains(&"bili") {
            requested.push("base");
        }
        if requested.contains(&"base") || a.b("online") {
            requested.push("python");
        }
        if requested.contains(&"base") {
            requested.push("media");
        }
        if a.b("enable") {
            v["bili"] = json!(true);
        }
        let imported = a["kit"].as_str().map(PathBuf::from);
        if let Some(path) = &imported {
            let digest = copy_hash(path, None, c)?;
            ensure!(digest == self.spec.s("sha256"), "离线包校验失败");
        }
        let mut fresh = vec![];
        let result = (|| {
            for p in PARTS {
                if !requested.contains(&p)
                    || (!(force && parts.contains(&p)) && self.installed(&v, p).is_ok())
                {
                    continue;
                }
                let name = format!("{p}-{}", uid());
                let target = self.dir.join(&name);
                fresh.push((p, target.clone()));
                let kit = imported.clone().unwrap_or_else(|| self.file());
                self.unpack(p, &kit, &target, c)?;
                v["dirs"][p] = json!(name);
                v["versions"][p] = self.part(p)["sha256"].clone();
                if p == "media" && parts.contains(&p) {
                    v["external"] = V::Null;
                    v["externalVersion"] = V::Null;
                }
                if a.b("online") && parts.contains(&p) {
                    self.online(&v, p, &target, c)?
                }
                v["checks"][p] = json!(tree(&target, c)?);
                self.smoke(&v, p, c)?;
            }
            if !fresh.is_empty() || v != old {
                c.check()?;
                self.commit(v, &old)?;
            }
            Ok(())
        })();
        if result.is_ok() {
            for p in parts {
                lock(&self.errors).remove(*p);
            }
        }
        if result.is_err() {
            for (_, dir) in fresh {
                let _ = fs::remove_dir_all(dir);
            }
        }
        result
    }
    fn online(&self, v: &V, p: &str, path: &Path, c: &Cancel) -> Result<()> {
        ensure!(
            matches!(v.s("source"), "cn" | "official"),
            "请先选择允许联网的来源"
        );
        let cn = v["source"] == "cn";
        let tmp = Stage::new(&self.dir)?;
        let py = || -> Result<Command> {
            let mut cmd = isolated(self.installed(v, "python")?.join("bin/python3.12"));
            cmd.current_dir(&tmp.0)
                .env("HOME", &tmp.0)
                .env("TMPDIR", &tmp.0)
                .args(["-I", "-B"]);
            Ok(cmd)
        };
        if p == "media" {
            let origin = if cn {
                "https://mirrors.tuna.tsinghua.edu.cn/ubuntu"
            } else {
                "https://archive.ubuntu.com/ubuntu"
            };
            let url = format!("{origin}/pool/universe/f/ffmpeg/ffmpeg_8.0.1-3ubuntu2_amd64.deb");
            let code="import sys,urllib.request as u; r=u.urlopen(sys.argv[1],timeout=30); assert r.geturl().startswith('https://'); data=r.read(2031749); assert len(data)==2031748;open('media.deb','xb').write(data)";
            capture(py()?.args(["-c", code, &url]), &[], c, 90, 65536)?;
            ensure!(
                hash_file(&tmp.0.join("media.deb"))?
                    == "15056a9a2e0c2e85a2b9dd141334a2f4585666fee60d0219017bac2e6f33b14c",
                "FFmpeg 文件校验失败"
            );
            capture(
                isolated("/usr/bin/dpkg-deb").current_dir(&tmp.0).args([
                    "--extract",
                    "media.deb",
                    "extracted",
                ]),
                &[],
                c,
                30,
                65536,
            )?;
            for bin in ["ffmpeg", "ffprobe"] {
                fs::copy(tmp.0.join("extracted/usr/bin").join(bin), path.join(bin))?;
            }
        } else if matches!(p, "base" | "bili") {
            let name = if p == "base" {
                "yt-dlp"
            } else {
                "bilibili-cli"
            };
            let meta = &self.spec["online"][name];
            let index = if cn {
                "https://mirrors.tuna.tsinghua.edu.cn/pypi/web/simple"
            } else {
                "https://pypi.org/simple"
            };
            atomic(
                &tmp.0.join("locked.txt"),
                format!(
                    "{name}=={} --hash=sha256:{}\n",
                    meta.s("version"),
                    meta.s("sha256")
                )
                .as_bytes(),
            )?;
            let args = [
                "-m",
                "pip",
                "--isolated",
                "--disable-pip-version-check",
                "--no-cache-dir",
            ];
            capture(
                py()?.args(args).args([
                    "download",
                    "--retries",
                    "1",
                    "--timeout",
                    "25",
                    "--no-deps",
                    "--only-binary=:all:",
                    "--require-hashes",
                    "-i",
                    index,
                    "-r",
                    "locked.txt",
                    "-d",
                    ".",
                ]),
                &[],
                c,
                130,
                262144,
            )?;
            let wheel = tmp.0.join(meta.s("filename"));
            ensure!(hash_file(&wheel)? == meta.s("sha256"), "组件包校验失败");
            capture(
                py()?
                    .args(args)
                    .args([
                        "install",
                        "--upgrade",
                        "--no-index",
                        "--no-deps",
                        "--no-compile",
                        "--target",
                    ])
                    .arg(path)
                    .arg(&wheel),
                &[],
                c,
                120,
                262144,
            )?;
            if path.join("bin").exists() {
                fs::remove_dir_all(path.join("bin"))?
            }
        }
        Ok(())
    }
    fn smoke(&self, v: &V, p: &str, c: &Cancel) -> Result<()> {
        let dir = if p == "media" {
            self.media_path(v)?
        } else {
            self.installed(v, p)?
        };
        match p {
            "media" => {
                let tmp = Stage::new(&self.dir)?;
                let file = tmp.0.join("sample.mp4");
                let mut cmd = ffbin(&dir, "ffmpeg");
                capture(
                    cmd.args([
                        "-nostdin",
                        "-v",
                        "error",
                        "-f",
                        "lavfi",
                        "-i",
                        "color=s=160x90:r=12",
                        "-t",
                        "0.25",
                        "-c:v",
                        "libx264",
                        "-threads",
                        "2",
                    ])
                    .arg(&file),
                    &[],
                    c,
                    20,
                    65536,
                )?;
                let data = capture(
                    ffbin(&dir, "ffprobe")
                        .args([
                            "-v",
                            "error",
                            "-show_entries",
                            "stream=width",
                            "-of",
                            "csv=p=0",
                        ])
                        .arg(&file),
                    &[],
                    c,
                    12,
                    131072,
                )?;
                ensure!(data.starts_with(b"160"), "FFmpeg 试剪失败")
            }
            "python" => {
                capture(
                    isolated(dir.join("bin/python3.12")).args([
                        "-I",
                        "-B",
                        "-c",
                        "import ssl,sqlite3,pip,sys; assert sys.version_info[:3]==(3,12,16)",
                    ]),
                    &[],
                    c,
                    20,
                    32768,
                )?;
            }
            "base" | "bili" => {
                let mut next = v.clone();
                next["bili"] = json!(p == "bili");
                self.invoke(&next, &json!({"op":"check","part":p}), c, |_| {})?;
            }
            _ => bail!("未知组件"),
        }
        Ok(())
    }
    pub fn configure(&self, a: &V) -> Result<V> {
        let action = a.field("action")?;
        let c = Cancel::new();
        if action == "enable" {
            self.require("bili", &c)?;
        }
        if action == "internal" {
            self.require("media", &c)?;
        }
        let _exclusive = self.exclusive()?;
        let old = lock(&self.config).clone();
        let mut v = old.clone();
        let mut verified = vec![];
        match action {
            "enable" | "disable" => v["bili"] = json!(action == "enable"),
            "rollback" => {
                ensure!(v["previous"].is_object(), "没有可回退的配置");
                v = old["previous"].clone();
                v["source"] = old["source"].clone();
                for p in PARTS {
                    if v["dirs"][p].is_string() {
                        self.check(&v, p, &c)?;
                        verified.push(p);
                    }
                }
            }
            "external" => {
                let path = Path::new(a.field("folder")?);
                ensure!(path.is_absolute(), "请选择可信目录");
                let path = path.canonicalize()?;
                v["externalVersion"] = json!(external_version(&path)?);
                v["external"] = json!(path);
                self.smoke(&v, "media", &c)?;
            }
            "internal" => {
                v["external"] = V::Null;
                v["externalVersion"] = V::Null;
                self.smoke(&v, "media", &c)?;
            }
            "source" => {
                let s = a.s("source");
                ensure!(matches!(s, "offline" | "cn" | "official"), "来源无效");
                v["source"] = json!(s);
            }
            _ => bail!("未知操作"),
        }
        if old != v {
            if action == "source" {
                save(&self.dir.join("active.json"), &v)?;
                *lock(&self.config) = v;
            } else {
                self.commit(v, &old)?
            }
            for part in verified {
                lock(&self.errors).remove(part);
            }
        }
        Ok(self.state())
    }
    fn check(&self, v: &V, p: &str, c: &Cancel) -> Result<()> {
        if !(p == "media" && v["external"].is_string()) {
            let dir = self.installed(v, p)?;
            ensure!(tree(&dir, c)? == v["checks"].s(p), "组件内容有变化，请修复");
        }
        self.smoke(v, p, c)
    }
    fn detect(&self, c: &Cancel) -> Result<()> {
        for p in PARTS {
            c.check()?;
            if p == "bili" && !self.bili() {
                continue;
            }
            let r = (|| -> Result<()> {
                self.require(p, c)?;
                let v = lock(&self.config).clone();
                self.check(&v, p, c)
            })();
            c.check()?;
            let mut errors = lock(&self.errors);
            if let Err(e) = r {
                errors.insert(p.into(), format!("{e:#}"));
            } else {
                errors.remove(p);
            }
        }
        Ok(())
    }
    pub fn ff(&self, bin: &str, c: &Cancel) -> Result<Command> {
        ensure!(matches!(bin, "ffmpeg" | "ffprobe"), "无效媒体工具");
        self.require("media", c)?;
        let dir = self.media_path(&lock(&self.config))?;
        Ok(ffbin(&dir, bin))
    }
    fn invoke(&self, v: &V, data: &V, c: &Cancel, mut update: impl FnMut(V)) -> Result<V> {
        let home = Stage::new(&self.dir)?;
        let mut cmd = isolated(self.installed(v, "python")?.join("bin/python3.12"));
        for f in ["bridge.py", "sources.py", "download.py"] {
            ensure!(
                hash_file(&self.resources.join("connectors").join(f))?
                    == self.spec["connectors"][f],
                "采集接口文件已损坏，请重新安装"
            )
        }
        let media = self.media_path(v)?;
        cmd.args(["-I", "-B"]);
        #[cfg(feature = "fault-injection")]
        if let Some(path) = std::env::var_os("TANG_TEST_PLATFORM") {
            cmd.arg("-c")
                .arg(include_str!("../../../tests/native/platform_peer.py"))
                .arg(path);
        }
        cmd.arg(self.resources.join("connectors/bridge.py"))
            .current_dir(&home.0)
            .env("HOME", &home.0)
            .env("TMPDIR", &home.0)
            .env("XDG_CACHE_HOME", &home.0)
            .env("TANG_PACKAGES", self.installed(v, "base")?)
            .env("LD_LIBRARY_PATH", media.join("lib"))
            .env(
                "PATH",
                std::env::join_paths([media.as_path(), Path::new("/usr/bin"), Path::new("/bin")])?,
            );
        if v.b("bili") {
            cmd.env("TANG_BILI", self.installed(v, "bili")?);
        }
        let mut pending = Vec::new();
        let mut result = None;
        let timeout = match data.s("op") {
            "login" => 170,
            "status" => 20,
            "download" => 7200,
            _ => 65,
        };
        pipe(
            &mut cmd,
            &serde_json::to_vec(data)?,
            c,
            timeout,
            2048,
            |chunk| {
                pending.extend_from_slice(chunk);
                ensure!(pending.len() <= 4194304, "站点消息过大");
                while let Some(pos) = pending.iter().position(|x| *x == b'\n') {
                    let line: V =
                        serde_json::from_slice(&pending[..pos]).context("平台工具返回异常")?;
                    pending.drain(..=pos);
                    if line["ok"].is_boolean() {
                        result = Some(line)
                    } else {
                        update(line)
                    }
                }
                Ok(())
            },
        )?;
        let mut line = result.context("平台工具无返回结果")?;
        ensure!(line.b("ok"), "{}", line.name("error", "平台操作失败"));
        Ok(line["data"].take())
    }
}
fn external_version(dir: &Path) -> Result<V> {
    ensure!(dir.is_absolute() && dir.is_dir(), "自选目录不可用");
    let mut out = json!({});
    for bin in ["ffmpeg", "ffprobe"] {
        let path = dir.join(bin).canonicalize()?;
        let stat = fs::metadata(&path)?;
        ensure!(
            stat.is_file() && stat.permissions().mode() & 0o111 != 0,
            "需要同时提供 FFmpeg 和 FFprobe"
        );
        out[bin] = json!([
            path,
            stat.dev(),
            stat.ino(),
            stat.ctime(),
            stat.ctime_nsec(),
            stat.len(),
            stat.modified()?
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos() as u64
        ]);
    }
    Ok(out)
}
fn ffbin(dir: &Path, bin: &str) -> Command {
    let mut cmd = isolated(dir.join(bin));
    cmd.env("LD_LIBRARY_PATH", dir.join("lib"));
    cmd
}

impl Engine {
    pub fn connector(&self, request: &V, c: &Cancel) -> Result<V> {
        if request.s("op") == "inspect" {
            ensure!(
                (1..=500).contains(&request.arr("links").len())
                    && request
                        .arr("links")
                        .iter()
                        .all(|l| l.as_str().is_some_and(|s| s.len() <= 4096)),
                "请提供 1 至 500 条作品链接"
            );
        }
        if matches!(request.s("op"), "query" | "status" | "login") {
            ensure!(self.runtime.bili(), "请先在设置中启用 B 站")
        }
        self.runtime.require("base", c)?;
        if self.runtime.bili() {
            self.runtime.require("bili", c)?;
        }
        let config = lock(&self.runtime.config).clone();
        let mut data = request.clone();
        if config.b("bili") && matches!(request.s("op"), "status" | "query" | "download") {
            data["account"] = self.runtime.credentials().unwrap_or_default();
        }
        self.runtime.invoke(&config, &data, c, |line| {
            if data["op"] == "login"
                && (line.s("qr").starts_with("data:image/png;base64,") || line.b("scanned"))
            {
                self.notify("qr", fields(&line, &["scanned", "qr"]));
            }
        })
    }
    pub fn query(&self, q: &V, c: &Cancel) -> Result<V> {
        ensure!(
            matches!(
                q.s("kind"),
                "keyword" | "author" | "hot" | "rank" | "detail"
            ),
            "查询类型无效"
        );
        ensure!(q.s("query").chars().count() <= 120, "关键词过长");
        q.range("limit", 5, 1, 30)?;
        q.range("page", 1, 1, 5)?;
        q.range("days", 0, 0, 3650)?;
        let mut list = self.connector(&json!({"op":"query","query":q}), c)?;
        for row in list.as_array_mut().context("查询出错")? {
            let key = format!("B站:{}:{}", row.s("bvid"), row.n("page", 1));
            if let Ok(a) = self.one(
                "SELECT data FROM assets WHERE origin=? AND trashed=0",
                [key],
            ) {
                if self.live(&a).is_ok() {
                    row["local"] = a["id"].clone();
                }
            }
        }
        Ok(list)
    }
    pub fn runtime_action(&self, method: &str, a: &V) -> Result<V> {
        let rt = &self.runtime;
        if matches!(method, "bili.cancel" | "runtime.cancel") {
            rt.cancel();
            return Ok(json!(true));
        }
        let working = rt.begin()?;
        if method == "bili.logout" {
            vault::set("platform:bili", None)?;
            self.refresh();
            return Ok(json!(true));
        }
        let c = &working.1;
        self.notify("runtime", rt.state());
        let response = (|| -> Result<()> {
            match method {
                "runtime.detect" => rt.detect(c)?,
                "runtime.source" => {
                    rt.configure(&json!({"action":"source","source":a["source"]}))?;
                }
                "runtime.install" => {
                    ensure!(
                        !self.jobs.busy() && lock(&self.sessions).is_empty(),
                        "请先等待制作任务完成"
                    );
                    let items = a
                        .arr("parts")
                        .iter()
                        .map(|v| v.as_str().unwrap_or_default())
                        .collect::<Vec<_>>();
                    rt.install(&items, a, c, true)?;
                }
                "runtime.configure" => {
                    rt.configure(a)?;
                }
                "bili.login" => {
                    let data = self.connector(&json!({"op":"login"}), c)?;
                    c.check()?;
                    data.field("sessdata")?;
                    vault::set("platform:bili", Some(&data.to_string()))?;
                }
                "bili.status" => {
                    ensure!(rt.logged(), "请先登录 B 站");
                    ensure!(
                        self.connector(&json!({"op":"status"}), c)? == true,
                        "登录已失效"
                    );
                }
                _ => bail!("未知环境命令"),
            }
            Ok(())
        })();
        drop(working);
        if method == "bili.login" {
            self.notify("qr", V::Null);
        }
        let value = rt.state();
        self.notify("runtime", value.clone());
        self.refresh();
        response?;
        Ok(if method.starts_with("bili.") {
            json!(true)
        } else {
            value
        })
    }
}
