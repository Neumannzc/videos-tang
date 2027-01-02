"""Single-operation media connector. Protocol is JSON on stdin and lines on stdout.
Only the desktop core chooses paths. Credentials never travel in command arguments.
"""
from __future__ import annotations
import asyncio
import base64
from datetime import datetime, timedelta
import html
from importlib import metadata
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import time
from zoneinfo import ZoneInfo

sys.path[:0] = [str(Path(__file__).resolve().parent), os.environ["TANG_PACKAGES"]]
if os.environ.get("TANG_BILI"):
    sys.path.insert(1, os.environ["TANG_BILI"])

from sources import BV, parse, resolve

TZ = ZoneInfo("Asia/Shanghai")


def send(**message):
    print(json.dumps(message, ensure_ascii=False), flush=True)


def text(value, limit=200):
    return " ".join(html.unescape(re.sub(r"<[^>]*>", "", str(value or ""))).split())[:limit]


def inspect_links(data):
    rows = []
    for item in data["links"]:
        try:
            post = parse(item)
            if data.get("resolve"):
                post = resolve(post)
            rows.append(dict(site=post.site, url=post.url, key=post.key, page=post.page))
        except ValueError as exc:
            rows.append(dict(error=str(exc)))
    return rows


def fetch(data):
    from download import check_media, extract, publication_time, verified_identity
    post = resolve(parse(data["url"]))
    last = 0.0

    def report(event):
        nonlocal last
        if event.get("status") != "downloading" or time.monotonic()-last < .4:
            return
        last = time.monotonic()
        send(stage="下载中", received=event.get("downloaded_bytes", 0),
             total=event.get("total_bytes") or event.get("total_bytes_estimate") or 0)
    dest = Path(data["dir"])
    if not dest.is_dir() or any(dest.iterdir()):
        raise ValueError("下载暂存目录无效。")
    height = data.get("height") or (1080 if post.site == "B站" else None)
    send(stage="解析媒体流")
    file, info = extract(post, dest, height, report, account=data.get("account"))
    send(stage="校验音视频")
    key, page = verified_identity(post, info)
    media = check_media(file, post.site == "SoundCloud", info)
    if height and (media.get("height") or 0) > height:
        raise ValueError("此作品不提供指定画质。")
    published = publication_time(info.get("timestamp"))
    return dict(file=file.name, title=text(info.get("title") or post.key), author=text(info.get("uploader")),
                description=text(info.get("description"), 1000), likes=info.get("like_count"), views=info.get("view_count"),
                published=published.isoformat() if published else None,
                key=key, page=page, site=post.site, url=post.url)


def check(part):
    if part == "bili":
        from bili_cli.cli import cli
        from bili_cli import client
        from bilibili_api import search
        if not all(t in cli.commands for t in ("hot", "rank", "search", "video", "user-videos")):
            raise ValueError("B 站命令集版本不兼容。")
        return {"version": metadata.version("bilibili-cli")}
    from download import YoutubeDL
    if parse("BV114h96GEyq:2").page != 2:
        raise ValueError("解析器检查失败。")
    return {"version": metadata.version("yt-dlp")}


async def login():
    from bilibili_api.login_v2 import QrCodeLogin, QrCodeLoginEvents
    with tempfile.TemporaryDirectory(prefix="login-") as folder:
        tempfile.tempdir = folder
        qr = QrCodeLogin()
        await qr.generate_qrcode()
        send(qr="data:image/png;base64," + base64.b64encode(qr.get_qrcode_picture().content).decode())
        for _ in range(70):
            await asyncio.sleep(2)
            status = await qr.check_state()
            if status == QrCodeLoginEvents.DONE:
                cred = qr.get_credential()
                return {k: str(getattr(cred, k) or "") for k in ("sessdata", "buvid3", "dedeuserid")}
            if status == QrCodeLoginEvents.TIMEOUT:
                break
            if status == QrCodeLoginEvents.CONF:
                send(scanned=True)
    raise ValueError("二维码已失效，请重新获取。")


def normalize(row, page=1):
    if not isinstance(row, dict):
        return None
    bvid = row.get("bvid", "")
    if not isinstance(bvid, str) or not re.fullmatch(BV, bvid):
        return None
    stat = row["stat"] if isinstance(row.get("stat"), dict) else {}
    owner = row["owner"] if isinstance(row.get("owner"), dict) else {}
    stamp = row.get("pubdate") or row.get("created") or row.get("ctime")
    duration = row.get("duration") or row.get("length")
    try:
        published = datetime.fromtimestamp(int(stamp), TZ).isoformat() if stamp else None
    except (TypeError, ValueError, OSError, OverflowError):
        published = None
    def metric(value):
        try:
            return int(value)
        except (ValueError, TypeError, OverflowError):
            return 0
    return dict(title=text(row.get("title")), bvid=bvid, page=page, author=text(owner.get("name") or row.get("author")),
                views=metric(stat.get("view") or row.get("play")), likes=metric(stat.get("like")),
                published=published,
                seconds=duration if isinstance(duration, int) else None, durationText=str(duration or ""),
                url=f"https://www.bilibili.com/video/{bvid}/?p={page}", description=text(row.get("description") or row.get("desc")))


async def query(data):
    # Use bilibili-cli's read-only client entry points directly. Do not run
    # its global auth discovery or permit arbitrary command-line arguments.
    from bili_cli import client
    from bilibili_api import search, Credential
    credential = Credential(**data["account"]) if data.get("account") else None
    q = data["query"]
    kind = q["kind"]
    word = str(q.get("query", "")).strip()[:120]
    limit = max(1, min(30, int(q.get("limit") or 5)))
    days = max(0, min(3650, int(q.get("days") or 0)))
    now = datetime.now(TZ)
    since = now - timedelta(days=days) if days else None
    order = q.get("order") or "relevance"
    if kind in ("keyword", "author", "detail") and not word:
        raise ValueError("请输入关键词、UP 主或作品编号。")
    if kind == "hot":
        raw = (await client.get_hot_videos(ps=max(10, limit))).get("list", [])
    elif kind == "rank":
        raw = (await client.get_rank_videos(day=7 if days == 7 else 3)).get("list", [])
    elif kind == "author":
        if not word.isdigit():
            users = await client.search_user(word)
            if not users:
                return []
            exact = next((u for u in users if isinstance(u, dict) and text(u.get("uname")) == word
                          and re.fullmatch(r"[1-9][0-9]*", str(u.get("mid")))), None)
            if not exact:
                raise ValueError("没有精确匹配到该 UP 主，请使用 UID 或完整用户名。")
            word = str(exact["mid"])
        raw = await client.get_user_videos(int(word), count=limit, credential=credential)
    elif kind == "keyword":
        dates = dict(time_start=since.date().isoformat(), time_end=(now+timedelta(days=1)).date().isoformat()) if since else {}
        sort = {"latest": search.OrderVideo.PUBDATE, "views": search.OrderVideo.CLICK}.get(order, search.OrderVideo.TOTALRANK)
        raw = (await search.search_by_type(word, search.SearchObjectType.VIDEO, order_type=sort, page_size=42,
                                          page=max(1, min(5, int(q.get("page") or 1))), **dates)).get("result", [])
    elif kind == "detail":
        post = parse(word)
        if post.site != "B站" or not re.fullmatch(BV, post.key):
            raise ValueError("请使用 BV 号查询详情。")
        if data.get("commentsOnly"):
            row = {"bvid": post.key, "page": post.page}
        else:
            info = await client.get_video_info(post.key, credential=credential)
            row = normalize(info, post.page)
            if not row or row["bvid"] != post.key:
                raise ValueError("作品详情缺少匹配的 BV 号。")
            row["pages"] = [dict(page=p["page"], title=text(p.get("part"))) for p in info.get("pages") or []
                            if isinstance(p, dict) and type(p.get("page")) is int and 1 <= p["page"] <= 99999][:60]
        try:
            from bilibili_api import bvid2aid, comment
            res = await asyncio.wait_for(comment.get_comments(
                bvid2aid(post.key), comment.CommentResourceType.VIDEO, order=comment.OrderType.LIKE,
                credential=credential), timeout=10)
            row["comments"] = [dict(name=text(c["member"]["uname"]), text=text(c["content"]["message"],400),
                                    likes=c["like"], date=datetime.fromtimestamp(c["ctime"], TZ).date().isoformat())
                               for c in (res.get("replies") or [])[:5]]
        except Exception:
            row["comments"] = []
        return [row]
    else:
        raise ValueError("暂不支持该平台操作。")
    rows = {}
    for item in raw or []:
        row = normalize(item)
        if not row:
            continue
        if since and kind not in ("hot","rank") and (not row["published"] or
                not since <= datetime.fromisoformat(row["published"]) <= now):
            continue
        rows.setdefault(row["bvid"], row)
    values = list(rows.values())
    if kind == "keyword" and order in ("views","latest"):
        values.sort(key=lambda r: r["views"] if order == "views" else r["published"] or "", reverse=True)
    return values[:limit]


def main(data):
    op = data["op"]
    if op == "inspect":
        return inspect_links(data)
    if op == "check":
        return check(data["part"])
    if op == "download":
        return fetch(data)
    if os.environ.get("TANG_BILI"):
        if op == "query":
            return asyncio.run(query(data))
        if op == "login":
            return asyncio.run(login())
        if op == "status":
            from bilibili_api import Credential
            return bool(asyncio.run(Credential(**data["account"]).check_valid()))
    raise ValueError("请在设置中先启用对应的平台。")


if __name__ == "__main__":
    try:
        send(ok=True, data=main(json.load(sys.stdin)))
    except Exception as exc:
        try:
            from download import explain
            msg = explain(exc)
        except ImportError:
            msg = "下载组件不完整，请在运行环境中修复。"
        if isinstance(exc, ModuleNotFoundError):
            msg = "组件缺少 " + str(exc.name) + "，请在设置中修复。"
        if type(exc).__name__ == "RateLimitError" or "限流" in str(exc):
            msg = "站点限流，已停止本批请求，请稍后再试。"
        send(ok=False, error=msg)
