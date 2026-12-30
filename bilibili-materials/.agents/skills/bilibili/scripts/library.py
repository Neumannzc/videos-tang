"""Bilibili library helper. Run with the project's .venv/bin/python."""
import argparse
import asyncio
from datetime import datetime, timedelta
import fcntl
import html
import json
from pathlib import Path
import re
import subprocess
import sys
import time
from zoneinfo import ZoneInfo

ROOT = Path(__file__).resolve().parents[4]
TZ = ZoneInfo("Asia/Shanghai")
INDEX = ROOT / "索引.jsonl"
VIDEOS = ROOT / "视频"
BV = r"BV[0-9A-Za-z]{10}"
BLOCK = re.compile(r"(?<!\d)(?:-412|-352|429|HTTP Error 412)(?!\d)|请求过于频繁|风控|站点限流", re.I)


def emit(data):
    print(json.dumps(data, ensure_ascii=False), flush=True)


def positive(value):
    n = int(value)
    if n < 1:
        raise argparse.ArgumentTypeError("必须为正整数")
    return n


def part(value):
    if not re.fullmatch(BV + r"(?::[1-9][0-9]*)?", value):
        raise argparse.ArgumentTypeError("使用 BV 号，或 BV号:分P序号")
    bvid, _, page = value.partition(":")
    return bvid, int(page or "1")


def current():
    """Only consider an indexed item present if its file is still in the library."""
    saved = {}
    if INDEX.exists():
        with INDEX.open(encoding="utf-8") as lines:
            for line in lines:
                if not line.strip():
                    continue
                r = json.loads(line)
                path = (ROOT / r["path"]).resolve()
                if path.is_relative_to(VIDEOS.resolve()) and path.is_file() and path.stat().st_size:
                    saved[(r["bvid"], r["page"])] = r["path"]
    return saved


def clean(value):
    return " ".join(html.unescape(re.sub(r"<[^>]*>", "", value or "")).split())


async def search_videos(args):
    from bilibili_api import search
    now = datetime.now(TZ)
    start = now - timedelta(days=args.days) if args.days else None
    dates = {}
    if start:
        dates = dict(time_start=start.date().isoformat(),
                     time_end=(now.date() + timedelta(days=1)).isoformat())
    order = {"views": search.OrderVideo.CLICK, "latest": search.OrderVideo.PUBDATE,
             "relevance": search.OrderVideo.TOTALRANK}[args.order]
    saved, rows, errors = current(), {}, []
    requests = 0
    for word in dict.fromkeys(args.words):
        for page in range(1, args.pages + 1):
            if requests:
                await asyncio.sleep(1.3)
            requests += 1
            try:
                result = await asyncio.wait_for(search.search_by_type(
                    word, search.SearchObjectType.VIDEO, order_type=order,
                    page=page, page_size=42, **dates), timeout=35)
            except Exception as err:
                errors.append([word, page, str(err)[:240] or type(err).__name__])
                if BLOCK.search(str(err)):
                    raise RuntimeError("站点限流，已停止搜索") from err
                break
            for raw in result.get("result") or []:
                bvid = raw.get("bvid") or ""
                if not re.fullmatch(BV, bvid) or bvid in rows:
                    continue
                stamp = datetime.fromtimestamp(int(raw.get("pubdate") or 0), TZ)
                if stamp > now or (start and stamp < start):
                    continue
                rows[bvid] = dict(bvid=bvid, title=clean(raw.get("title")),
                    author=clean(raw.get("author")), views=int(raw.get("play") or 0),
                    published=stamp.isoformat(timespec="seconds"), duration=raw.get("duration"),
                    description=clean(raw.get("description"))[:100],
                    url=f"https://www.bilibili.com/video/{bvid}/",
                    local=saved.get((bvid, 1)))
            if not result.get("result") or page >= int(result.get("numPages") or args.pages):
                break
    items = list(rows.values())
    if args.order != "relevance":
        items.sort(key=lambda r: r["views" if args.order == "views" else "published"], reverse=True)
    emit(dict(candidates=len(items), order=args.order, since=start and start.isoformat(),
              errors=errors, results=items[:args.limit]))
    return int(bool(errors))


def fetch(bvid, page, folder, height):
    """Ask the independent downloader for one verified file, then build a catalog row."""
    command = ROOT.parent / "dowloud-materials/下载.sh"
    row = {}
    with subprocess.Popen([str(command), f"{bvid}:{page}", "-o", str(folder),
                           "--height", str(height)], text=True, stdout=subprocess.PIPE) as proc:
        for line in proc.stdout:
            row = json.loads(line)
            if row.get("status") == "running":
                emit(row)
    if not row:
        raise RuntimeError("下载器未就绪，请检查 dowloud-materials 环境")
    if proc.returncode or row.get("status") not in ("done", "existing"):
        raise RuntimeError(row.get("message") or "下载失败")
    path = Path(row["path"]).resolve()
    if path.parent != folder.resolve() or not path.is_file():
        raise ValueError("下载文件不在目标目录")
    row.pop("status")
    row.pop("site")
    row.update(bvid=bvid, page=page, path=str(path.relative_to(ROOT)),
               url=f"https://www.bilibili.com/video/{bvid}/?p={page}",
               saved=datetime.now(TZ).isoformat(timespec="seconds"))
    return row


async def public_comments(bvid):
    from bilibili_api import bvid2aid, comment
    result = await asyncio.wait_for(comment.get_comments(
        bvid2aid(bvid), comment.CommentResourceType.VIDEO,
        order=comment.OrderType.LIKE), timeout=12)
    return [dict(id=str(c["rpid"]), name=c["member"]["uname"], text=c["content"]["message"],
                 likes=c["like"], replies=c["rcount"],
                 date=datetime.fromtimestamp(c["ctime"], TZ).date().isoformat())
            for c in (result.get("replies") or [])[:3]]


def write_catalog():
    """Build an offline script from verified, still present index entries."""
    assets = ROOT / "assets"
    covers = assets / "covers"
    covers.mkdir(parents=True, exist_ok=True)
    rows = {}
    if INDEX.exists():
        for line in INDEX.read_text(encoding="utf-8").splitlines():
            if not line.strip():
                continue
            r = json.loads(line)
            path = (ROOT / r["path"]).resolve()
            if not (path.is_relative_to(VIDEOS.resolve()) and path.is_file() and path.stat().st_size):
                continue
            bv, page = r["bvid"], int(r["page"])
            if not re.fullmatch(BV, bv) or page < 1:
                continue
            key = bv if page == 1 else f"{bv}:{page}"
            poster = covers / f"{bv}_p{page}.jpg"
            if not poster.is_file():
                try:
                    subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-n", "-ss",
                                    str(min(12, r["seconds"] * .18)), "-i", str(path),
                                    "-frames:v", "1", "-vf", "scale=1280:720:force_original_aspect_ratio=decrease",
                                    "-q:v", "3", str(poster)], check=True, timeout=25,
                                   capture_output=True)
                except (OSError, subprocess.SubprocessError):
                    emit(dict(warning="无法生成封面", bvid=bv))
            r.update(key=key, page=page, topic=r.get("topic") or "素材",
                     url=f"https://www.bilibili.com/video/{bv}/?p={page}",
                     poster=poster.relative_to(ROOT).as_posix() if poster.is_file() else None)
            rows[key] = r
    # Preserve the original selection order within each download batch.
    items = sorted(rows.values(), key=lambda r: r.get("batch") or r["saved"][:10], reverse=True)
    out = assets / "videos.js"
    temp = out.with_suffix(".js.tmp")
    temp.write_text("const catalog = " + json.dumps(items, ensure_ascii=False,
                    indent=2).replace("<", r"\u003c") + ";\n", encoding="utf-8")
    temp.replace(out)
    return len(items)


def catalog():
    with (ROOT / ".library.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        emit(dict(videos=write_catalog(), page="index.html"))
    return 0


def download(args):
    topic = re.sub(r'[/\\:*?"<>|\x00-\x1f]', "_", args.topic).strip(" .")[:48] or "素材"
    folder = VIDEOS / f"{datetime.now(TZ):%Y-%m-%d}_{topic}"
    if not folder.resolve().is_relative_to(ROOT):
        raise ValueError("目标目录超出素材库")
    added = skipped = failed = 0
    with (ROOT / ".library.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        batch = datetime.now(TZ).isoformat(timespec="seconds")
        saved = current()
        snapshots = {}
        for bvid, page in dict.fromkeys(args.videos):
            if args.limit and added >= args.limit:
                break
            if (bvid, page) in saved:
                skipped += 1
                emit(dict(existing=saved[bvid, page], bvid=bvid, page=page))
                continue
            if added or failed:
                time.sleep(2)
            try:
                row = fetch(bvid, page, folder, args.height)
            except (OSError, ValueError, RuntimeError, subprocess.SubprocessError, KeyError) as exc:
                failed += 1
                emit(dict(bvid=bvid, page=page, error=str(exc)))
                if BLOCK.search(str(exc)):
                    break
                continue
            row.update(topic=topic, batch=batch)
            limited = False
            if bvid not in snapshots:
                try:
                    comments = asyncio.run(public_comments(bvid))
                    snapshots[bvid] = dict(comments=comments, time=datetime.now(TZ).strftime("%Y-%m-%d %H:%M"))
                except Exception as exc:
                    limited = bool(BLOCK.search(str(exc)))
                    snapshots[bvid] = {}
                    emit(dict(warning="评论限流，停止后续请求" if limited else "未能读取公开评论", bvid=bvid))
            row.update(snapshots[bvid])
            with INDEX.open("a", encoding="utf-8") as out:
                out.write(json.dumps(row, ensure_ascii=False) + "\n")
            saved[bvid, page] = row["path"]
            added += 1
            emit({k: v for k, v in row.items() if k not in ("comments", "description")})
            if limited:
                break
        if added:
            try:
                write_catalog()
            except (OSError, ValueError, KeyError) as exc:
                emit(dict(warning="入库已保存，页面更新失败", error=str(exc)))
    emit(dict(added=added, existing=skipped, failed=failed))
    return int(bool(failed))


def main():
    parser = argparse.ArgumentParser()
    commands = parser.add_subparsers(dest="action", required=True)
    s = commands.add_parser("search", help="按关键词搜索视频，不下载")
    s.add_argument("words", nargs="+")
    s.add_argument("--days", type=positive)
    s.add_argument("--pages", type=positive, default=1)
    s.add_argument("--order", choices=["views", "latest", "relevance"], default="views")
    s.add_argument("--limit", type=positive, default=20)
    d = commands.add_parser("download", help="按 BV 号下载指定视频或分 P")
    d.add_argument("videos", type=part, nargs="+")
    d.add_argument("--height", type=positive, default=1080)
    d.add_argument("--topic", default="素材")
    d.add_argument("--limit", type=positive, help="最多新增的数量")
    commands.add_parser("catalog", help="离线重建 index.html 的视频列表与封面")
    args = parser.parse_args()
    if args.action == "catalog":
        return catalog()
    return asyncio.run(search_videos(args)) if args.action == "search" else download(args)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (RuntimeError, ValueError, OSError) as error:
        emit({"error": str(error)})
        sys.exit(1)

