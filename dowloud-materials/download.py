"""Download one public post into the requested directory. JSON lines on stdout."""
import argparse
from datetime import datetime
import fcntl
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time
from zoneinfo import ZoneInfo

import requests
from yt_dlp import YoutubeDL
from yt_dlp.utils import DownloadError, sanitize_filename

from sources import BV, douyin, kuaishou, parse, resolve

ROOT = Path(__file__).resolve().parent
DEFAULT = ROOT / "下载"
TZ = ZoneInfo("Asia/Shanghai")
TYPES = {"mp4", "m4v", "flv", "webm", "mkv", "mov", "ts", "3gp", "m4a", "mp3", "ogg", "opus", "wav", "flac", "aac"}
LIMIT = re.compile(r"\b(?:412|429)\b|-352|频繁|风控")
if not os.environ.get("TANG_PACKAGES"):
    os.environ["PATH"] = os.pathsep.join([str(Path.home() / ".local/bin"),
                                          str(Path.home() / ".local/node/bin"), os.environ["PATH"]])


def emit(**event):
    print(json.dumps(event, ensure_ascii=False), flush=True)


def explain(exc):
    if isinstance(exc, (ValueError, FileNotFoundError, PermissionError)) and not isinstance(exc, requests.RequestException):
        return str(exc)
    raw = str(exc)
    if LIMIT.search(raw):
        return "站点限流，请稍后再试。"
    if re.search("login|cookie|sign in|premium|verify|captcha|403|登录|会员|验证|region|country", raw, re.I):
        return "站点要求登录、验证或限制了访问，无法直接下载此作品。"
    if "No space left" in raw:
        return "目标磁盘空间不足。"
    if re.search("timeout|timed out|connection|resolve|network|SSL", raw, re.I):
        return "连接站点失败，请检查网络。"
    if re.search("format is not available|No video formats", raw, re.I):
        return "没有符合要求的媒体流，请检查画质限制或作品是否为视频。"
    return "未能下载有效媒体，请检查作品是否公开、链接是否完整或站点解析方式是否有变。"


def check_media(path, audio_only=False, meta=None):
    meta = meta or {}
    result = subprocess.run(["ffprobe", "-v", "error", "-protocol_whitelist", "file",
        "-show_entries", "stream=codec_type,width,height:stream_disposition=attached_pic:format=duration",
        "-of", "json", str(path)], capture_output=True, text=True, check=True, timeout=45)
    info = json.loads(result.stdout)
    video = next((s for s in info["streams"] if s["codec_type"] == "video"
                  and not s.get("disposition", {}).get("attached_pic")), {})
    audio = any(s["codec_type"] == "audio" for s in info["streams"])
    seconds = float(info["format"].get("duration") or 0)
    if not seconds > 0 or (not audio_only and not video.get("height")):
        raise ValueError("文件缺少有效视频或时长。")
    if (audio_only or meta.get("acodec") not in (None, "none")) and not audio:
        raise ValueError("文件缺少音轨。")
    if meta.get("duration") and seconds + 3 < float(meta["duration"]) * .98:
        raise ValueError("文件时长不完整。")
    return dict(seconds=round(seconds, 2), height=video.get("height"), width=video.get("width"),
                audio=audio, size=path.stat().st_size)


def safe(value, length):
    name = sanitize_filename(str(value), restricted=False).strip(" .")
    return name.encode()[:length].decode(errors="ignore").strip(" .") or "作品"


def publication_time(stamp):
    """An optional date from an extractor is not evidence of a broken file."""
    try:
        return datetime.fromtimestamp(float(stamp), TZ) if stamp else None
    except (TypeError, ValueError, OSError, OverflowError):
        return None


def verified_identity(post, info):
    """Use the extractor's work and part, never the requested URL as evidence."""
    if post.site != "B站":
        actual = str(info.get("id") or "")
        # Reddit post ids can differ from the id of an embedded video.
        if post.key and post.site in {"抖音", "快手", "小红书", "西瓜视频", "YouTube"} and actual != post.key:
            raise ValueError("下载结果与请求的作品编号不一致，或缺少可核对的编号，已停止保存。")
        return post.key or actual, post.page
    # yt-dlp identifies a part as BV…_pN. A bare BV without a separate
    # part number only identifies the default first part.
    match = re.fullmatch(rf"({BV})(?:_p([1-9][0-9]{{0,4}}))?", str(info.get("id") or info.get("bvid") or ""))
    error = "下载结果与请求的作品或分 P 不一致，或缺少可核对的编号，已停止保存。"
    if not match:
        raise ValueError(error)
    bvid, part = match.groups()
    if (info.get("bvid") and info["bvid"] != bvid) or (post.key.startswith("BV") and post.key != bvid):
        raise ValueError(error)
    if post.key.startswith("av"):
        # The bundled yt-dlp exposes the numeric id in its legacy archive id.
        aid = post.key[2:]
        archive = f"bilibili {aid}_part{post.page}"
        if info.get("aid") is not None:
            if str(info["aid"]) != aid:
                raise ValueError(error)
        elif not isinstance(ids := info.get("_old_archive_ids"), (list, tuple)) or archive not in ids:
            raise ValueError(error)
    page = info.get("page")
    if page is not None and (not re.fullmatch(r"[1-9][0-9]{0,4}", str(page)) or (part and str(page) != part)):
        raise ValueError(error)
    actual = int(part or page or 1)
    if actual != post.page:
        raise ValueError(error)
    return bvid, actual


def existing(directory, prefix, audio_only=False, height=None):
    if not prefix:
        return
    oversized = False
    for p in directory.iterdir():
        if (p.name.startswith(prefix + " - ") and p.suffix[1:] in TYPES and not p.is_symlink()
                and p.is_file() and p.stat().st_size):
            try:
                info = check_media(p, audio_only)
            except (ValueError, subprocess.CalledProcessError, subprocess.TimeoutExpired):
                continue
            if height and (info["height"] or 0) > height:
                oversized = True
                continue
            return dict(status="existing", path=str(p), title=p.stem.split(" - ", 1)[1], **info)
    if oversized:
        raise ValueError("已有视频超过指定高度，原文件已保留。请更换保存目录或调整画质上限。")


class Log:
    def debug(self, msg):
        pass

    warning = error = debug


def extract(post, temp, height, progress, *, account=None):
    direct = None
    if post.site in ("抖音", "快手"):
        try:
            direct = (douyin if post.site == "抖音" else kuaishou)(post)
        except (requests.RequestException, ValueError, AttributeError, TypeError) as exc:
            if LIMIT.search(str(exc)):
                raise
    if direct:
        direct.update(extractor=post.site, extractor_key=post.site, webpage_url=post.url)
    limit = f"[height<={height}]" if height and not direct else ""
    selection = f"bv{limit}+ba/b{limit}/bv{limit}"
    opts = dict(outtmpl="media.%(ext)s", paths={"home": str(temp)}, noplaylist=True,
                playlist_items="1", quiet=True, logger=Log(), cachedir=False, color="no_color",
                socket_timeout=25, retries=2, fragment_retries=2, extractor_retries=1,
                skip_unavailable_fragments=False, merge_output_format="mp4/mkv",
                format_sort=["res", "vcodec:h264", "acodec:aac"],
                format="ba/b" if post.site == "SoundCloud" else selection,
                progress_hooks=[progress],
                js_runtimes={"node": {"path": os.environ["TANG_NODE"]} if "TANG_NODE" in os.environ else {}},
                match_filter=lambda info, **_: "不下载直播" if info.get("is_live") else None)
    with YoutubeDL(opts) as ydl:
        if post.site == "B站" and account:
            for name, key in (("SESSDATA", "sessdata"), ("buvid3", "buvid3"), ("DedeUserID", "dedeuserid")):
                if account.get(key):
                    ydl.cookiejar.set_cookie(requests.cookies.create_cookie(
                        name, account[key], domain=".bilibili.com", secure=True))
        if direct:
            info = ydl.process_ie_result(direct, download=True)
        else:
            info = ydl.extract_info(post.url, download=True)
    if info and "entries" in info:
        info = next((i for i in info["entries"] if i), None)
    files = [p for p in temp.iterdir() if p.stem == "media" and p.suffix[1:] in TYPES and p.is_file()]
    if not info or len(files) != 1:
        raise ValueError("没有找到单条可保存的公开作品。")
    return files[0], info


def destination(value):
    if value is None:
        return DEFAULT
    if not isinstance(value, str) or not value.strip() or any(ord(c) < 32 for c in value):
        raise ValueError("保存目录无效。")
    path = Path(value.strip()).expanduser()
    if not path.is_absolute():
        raise ValueError("请使用完整的文件夹路径，如 ~/Videos。")
    return path.resolve()


def download(text, folder, height=None):
    post = resolve(parse(text))
    if post.site == "B站" and height is None:
        height = 1080
    audio_only = post.site == "SoundCloud"
    folder.mkdir(parents=True, exist_ok=True)
    if not all(shutil.which(cmd) for cmd in ("ffmpeg", "ffprobe")):
        raise ValueError("请先安装 FFmpeg 和 ffprobe。")
    old = existing(folder, post.prefix, audio_only, height)
    if old:
        return dict(site=post.site, **old)
    last = 0

    def progress(event):
        nonlocal last
        if time.monotonic() - last < .6 or event.get("status") != "downloading":
            return
        last = time.monotonic()
        emit(status="running", stage="下载中", received=event.get("downloaded_bytes"),
             total=event.get("total_bytes") or event.get("total_bytes_estimate"))

    emit(status="running", site=post.site, stage="解析作品")
    with tempfile.TemporaryDirectory(prefix=".tang-", dir=folder) as tmp:
        file, info = extract(post, Path(tmp), height, progress)
        emit(status="running", stage="校验文件")
        verified_identity(post, info)
        media = check_media(file, audio_only, info)
        if height and (media["height"] or 0) > height:
            raise ValueError("视频超过指定高度，未保存。")
        prefix = post.prefix or f"{post.site}_{safe(info['id'], 60)}"
        title = str(info.get("title") or prefix)
        target = folder / (prefix + " - " + safe(title, 138) + file.suffix)
        published = publication_time(info.get("timestamp"))
        receipt = dict(status="done", site=post.site, path=str(target), title=title,
                       author=info.get("uploader"), views=info.get("view_count"), likes=info.get("like_count"),
                       published=published.date().isoformat() if published else None,
                       description=str(info.get("description") or "")[:500], **media)
        # Commit only complete files. Serialize simultaneous CLI and web submissions.
        fd = os.open(folder, os.O_RDONLY | os.O_DIRECTORY)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX)
            old = existing(folder, prefix, audio_only, height)
            if old:
                return dict(site=post.site, **old)
            if os.path.lexists(target):
                raise ValueError("目标文件已存在，请检查后换一个文件夹。")
            file.rename(target)
        finally:
            os.close(fd)
        return receipt


def main():
    parser = argparse.ArgumentParser(description="下载一条公开作品到指定文件夹")
    parser.add_argument("link", help="视频页面链接、分享文本或 BV号:分P")
    parser.add_argument("-o", "--output", help="目标文件夹，默认保存到下载器的「下载」目录")
    parser.add_argument("--height", type=int, help="最大视频高度，B 站默认 1080")
    args = parser.parse_args()
    try:
        if args.height is not None and args.height < 1:
            raise ValueError("画质上限应为正整数。")
        emit(**download(args.link, destination(args.output), args.height))
    except (OSError, ValueError, RuntimeError, DownloadError, subprocess.SubprocessError, requests.RequestException) as exc:
        emit(status="error", message=explain(exc))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
