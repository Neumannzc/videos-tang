"""Local UI for the same single-post CLI used in chat."""
import asyncio
import json
import os
from pathlib import Path
import re
import signal
import sys

from aiohttp import web

from download import DEFAULT, ROOT, destination
from sources import BV, SITES, parse

sys.path.insert(0, str(ROOT.parent / "shared"))
from local_service import LocalService

LIBRARY = ROOT.parent / "bilibili-materials"
HELPER = LIBRARY / ".agents/skills/bilibili/scripts/library.py"


def command(data):
    if not isinstance(data, dict):
        raise ValueError("请输入作品链接。")
    post = parse(data.get("link"))
    topic = data.get("topic")
    if topic is not None:
        if post.site != "B站" or not re.fullmatch(BV, post.key):
            raise ValueError("分类入库需要含 BV 号的完整 B 站链接。")
        if not isinstance(topic, str) or not re.fullmatch(r'[\w \u3000·（）()，、-]{1,36}', topic.strip()):
            raise ValueError("分类请填写 1 至 36 个汉字、字母、数字或常用分隔符。")
        args = [LIBRARY / ".venv/bin/python", HELPER, "download", f"{post.key}:{post.page}",
                "--topic", topic.strip(), "--limit", "1"]
    else:
        folder = destination(data.get("folder"))
        args = [sys.executable, ROOT / "download.py", post.url, "-o", folder]
    return post, args


class Downloads(LocalService):
    def __init__(self):
        super().__init__(ROOT, 18766, "视频下载器", {"index.html", "assets/app.js", "assets/style.css"})
        self.task = None
        self.choosing = False

    def routes(self, app):
        app.router.add_get("/api/config", self.config)
        app.router.add_post("/api/inspect", self.inspect)
        app.router.add_post("/api/choose", self.choose)
        app.router.add_post("/api/download", self.submit)
        app.router.add_post("/api/open", self.open_folder)
        app.on_cleanup.append(self.cleanup)

    async def config(self, request):
        topics = set()
        try:
            with (LIBRARY / "索引.jsonl").open(encoding="utf-8") as lines:
                for line in lines:
                    if line.strip():
                        topics.add(json.loads(line)["topic"])
        except (OSError, KeyError, TypeError, ValueError):
            pass
        return web.json_response({"folder": str(DEFAULT), "sites": list(SITES),
                                  "topics": sorted(t for t in topics if isinstance(t, str))})

    async def inspect(self, request):
        try:
            data = await request.json()
            post = parse(data.get("link") if isinstance(data, dict) else None)
            return web.json_response(dict(site=post.site, key=post.key, page=post.page,
                                          library=post.site == "B站" and bool(re.fullmatch(BV, post.key))))
        except ValueError as exc:
            return web.json_response({"message": str(exc)}, status=400)

    async def choose(self, request):
        if self.choosing:
            return web.json_response({"message": "请先关闭已打开的选择窗口。"}, status=409)
        self.choosing = True
        proc = None
        try:
            proc = await asyncio.create_subprocess_exec(
                "zenity", "--file-selection", "--directory", "--title=选择视频保存文件夹",
                stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.DEVNULL)
            out, _ = await asyncio.wait_for(proc.communicate(), 180)
            if proc.returncode == 1:
                return web.json_response({})
            if proc.returncode:
                raise OSError
            return web.json_response({"folder": out.decode().rstrip("\n")})
        except (OSError, TimeoutError):
            return web.json_response({"message": "无法打开选择窗口，请直接填写文件夹路径。"}, status=503)
        finally:
            self.choosing = False
            if proc and proc.returncode is None:
                proc.terminate()
                await proc.wait()

    async def open_folder(self, request):
        if self.state["status"] not in ("done", "existing"):
            return web.json_response({"message": "暂无完成的下载。"}, status=409)
        path = Path(self.state["path"]).parent
        try:
            if not path.is_dir():
                raise FileNotFoundError
            proc = await asyncio.create_subprocess_exec("xdg-open", str(path))
            if await proc.wait():
                raise OSError
            return web.json_response({})
        except OSError:
            return web.json_response({"message": "无法打开目录，请复制路径查看。"}, status=503)

    async def submit(self, request):
        try:
            post, args = command(await request.json())
        except (ValueError, RuntimeError, OSError) as exc:
            return web.json_response({"message": str(exc)}, status=400)
        if self.task and not self.task.done():
            return web.json_response(self.state, status=409)
        self.state = dict(status="running", site=post.site, stage="准备下载")
        self.task = asyncio.create_task(self.worker(args))
        return web.json_response(self.state, status=202)

    async def worker(self, args):
        proc = None
        try:
            proc = await asyncio.create_subprocess_exec(
                *args, cwd=ROOT, start_new_session=True,
                stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.DEVNULL)
            result = {}
            async with asyncio.timeout(7200):
                async for line in proc.stdout:
                    if not line.startswith(b"{"):
                        continue
                    event = json.loads(line)
                    if event.get("status") == "running":
                        self.state.update(event)
                    elif event.get("status"):
                        result = event
                    elif event.get("existing") and isinstance(event["existing"], str):
                        result = dict(status="existing", path=str(LIBRARY / event["existing"]))
                    elif event.get("path"):
                        result = dict(event, status="done", path=str(LIBRARY / event["path"]))
                    elif event.get("error"):
                        result = dict(status="error", message=event["error"])
                code = await proc.wait()
            if code or not result or result["status"] == "error":
                raise ValueError(result.get("message") or "未能完成下载，请检查公开链接和保存目录。")
            self.state = {"site": result.get("site") or self.state.get("site", "B站"), **{k: result[k] for k in
                          ("status", "path", "title", "size", "seconds", "height", "width", "audio") if k in result}}
        except TimeoutError:
            self.state = dict(status="error", message="下载超时，请稍后再试。")
        except (OSError, ValueError) as exc:
            self.state = dict(status="error", message=str(exc))
        finally:
            if proc and proc.returncode is None:
                try:
                    os.killpg(proc.pid, signal.SIGTERM)
                except ProcessLookupError:
                    pass
                await proc.wait()

    async def cleanup(self, app):
        if self.task and not self.task.done():
            self.task.cancel()
            await asyncio.gather(self.task, return_exceptions=True)


if __name__ == "__main__":
    Downloads().run()
