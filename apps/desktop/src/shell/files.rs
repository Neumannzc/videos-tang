use super::*;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use gtk::prelude::*;
use std::{
    io::{Read, Write},
    os::unix::fs::DirBuilderExt,
};
pub fn regular(path: &Path) -> Result<File> {
    let f = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    ensure!(f.metadata()?.is_file(), "请选择普通文件");
    Ok(f)
}
pub fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let f = regular(path)?;
    ensure!(f.metadata()?.len() <= limit, "文件过大");
    let mut bytes = Vec::new();
    f.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "文件过大");
    Ok(bytes)
}
pub fn save(path: &Path, bytes: &[u8], replace: bool) -> Result<()> {
    let parent = path.parent().context("无法使用此路径")?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(parent)?;
    let tmp = parent.join(format!(".{}.part", uid()));
    let mut out = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    let r = (|| {
        out.write_all(bytes)?;
        out.sync_all()?;
        if replace {
            fs::rename(&tmp, path)?;
        } else {
            fs::hard_link(&tmp, path)?;
        }
        File::open(parent)?.sync_all()?;
        Ok(())
    })();
    let _ = fs::remove_file(&tmp);
    r
}
pub fn media_file(path: &Path) -> bool {
    matches!(
        path.extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase()
            .as_str(),
        "mp4"
            | "m4v"
            | "webm"
            | "mov"
            | "mkv"
            | "avi"
            | "ts"
            | "mts"
            | "flv"
            | "wmv"
            | "mpg"
            | "mpeg"
            | "m2ts"
            | "ogv"
            | "mp3"
            | "m4a"
            | "ogg"
            | "opus"
            | "wav"
            | "flac"
            | "aac"
            | "png"
            | "jpg"
            | "jpeg"
            | "webp"
            | "bmp"
            | "avif"
    )
}
pub enum Choose {
    Folder,
    File,
    Many,
    Save(String),
}
pub fn choose(
    win: &Window,
    title: &'static str,
    kind: Choose,
    patterns: &'static str,
) -> Result<Vec<PathBuf>> {
    use gtk::{FileChooserAction as Mode, FileChooserDialog, ResponseType as Reply};
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let w = win.clone();
    win.run_on_main_thread(move || {
        let action = match kind {
            Choose::Folder => Mode::SelectFolder,
            Choose::Save(_) => Mode::Save,
            _ => Mode::Open,
        };
        let parent = w.gtk_window().ok();
        let ok = if action == Mode::Save {
            "保存"
        } else {
            "选择"
        };
        let dialog = FileChooserDialog::with_buttons(
            Some(title),
            parent.as_ref(),
            action,
            &[("取消", Reply::Cancel), (ok, Reply::Accept)],
        );
        dialog.set_modal(true);
        dialog.set_select_multiple(matches!(kind, Choose::Many));
        dialog.set_create_folders(true);
        dialog.set_show_hidden(patterns == "key");
        if let Choose::Save(name) = kind {
            dialog.set_current_name(&name);
            dialog.set_do_overwrite_confirmation(true);
        }
        if !matches!(patterns, "" | "key") {
            let filter = gtk::FileFilter::new();
            for ext in patterns.split_whitespace() {
                if ext.ends_with("/*") {
                    filter.add_mime_type(ext)
                } else {
                    filter.add_pattern(&format!("*.{ext}"));
                    filter.add_pattern(&format!("*.{}", ext.to_uppercase()));
                }
            }
            filter.set_name(Some(title));
            dialog.add_filter(filter);
        }
        let paths = if dialog.run() == Reply::Accept {
            dialog.filenames()
        } else {
            vec![]
        };
        dialog.close();
        let _ = tx.send(paths);
    })?;
    let selected = rx.recv()?;
    ensure!(
        selected
            .iter()
            .all(|p| p.is_absolute() && p.to_str().is_some()),
        "请选择名称编码有效的本机文件"
    );
    Ok(selected)
}
pub fn folder(w: &Window, title: &'static str) -> Result<Option<PathBuf>> {
    Ok(choose(w, title, Choose::Folder, "")?.into_iter().next())
}
pub fn subtitles(w: &Window, method: &str, a: &V) -> Result<V> {
    if method == "studio.importSubs" {
        let Some(file) = choose(w, "导入字幕", Choose::File, "srt vtt ass ssa")?.pop() else {
            return Ok(V::Null);
        };
        return Ok(json!(STANDARD.encode(read(&file, 4 * 1024 * 1024)?)));
    }
    let ext = get(a, "format");
    let name = get(a, "name").trim();
    ensure!(
        matches!(ext, "srt" | "vtt" | "ass")
            && !name.is_empty()
            && name.chars().count() <= 80
            && !name.contains(['/', '\\', '\0']),
        "字幕格式或名称无效"
    );
    let content = get(a, "text");
    ensure!(
        !content.is_empty() && content.len() <= 8 * 1024 * 1024,
        "字幕为空或超出上限"
    );
    let Some(mut file) = choose(w, "导出字幕", Choose::Save(format!("{name}.{ext}")), "")?.pop()
    else {
        return Ok(V::Null);
    };
    let append = !file
        .extension()
        .is_some_and(|v| v.eq_ignore_ascii_case(ext));
    if append {
        file = PathBuf::from(format!("{}.{ext}", file.display()));
    }
    save(&file, content.as_bytes(), !append)?;
    Ok(json!(file))
}
pub struct Recording {
    pub path: PathBuf,
    out: File,
    left: usize,
    at: Instant,
}
impl Drop for Recording {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
impl Recording {
    pub fn new(id: &str, left: usize) -> Result<Self> {
        ensure!(
            (25..=96 * 1024 * 1024).contains(&left),
            "录音为空或超过 96 MiB 上限"
        );
        let dir = tang_protocol::user_data().join("native/recordings");
        tang_protocol::private_dir(&dir)?;
        for file in fs::read_dir(&dir)?.flatten() {
            if valid_id(&file.file_name().to_string_lossy())
                && file
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|stamp| stamp.elapsed().ok())
                    .is_some_and(|d| d.as_secs() > 86400)
            {
                let _ = fs::remove_file(file.path());
            }
        }
        let path = dir.join(id);
        let out = File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&path)?;
        Ok(Self {
            path,
            out,
            left,
            at: Instant::now(),
        })
    }
    pub fn append(&mut self, b: &[u8]) -> Result<()> {
        ensure!(
            self.at.elapsed().as_secs() < 180
                && !b.is_empty()
                && b.len() <= self.left
                && b.len() <= 262144,
            "录音分块超出范围或已过期"
        );
        self.out.write_all(b)?;
        self.left -= b.len();
        Ok(())
    }
    pub fn finish(&self) -> Result<()> {
        ensure!(
            self.left == 0 && self.at.elapsed().as_secs() < 180,
            "录音数据不完整或已过期"
        );
        self.out.sync_all()?;
        Ok(())
    }
}
