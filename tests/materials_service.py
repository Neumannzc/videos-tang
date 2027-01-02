"""Standalone material services, using temporary catalogs and loopback only."""
import argparse
import asyncio
import importlib.util
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from aiohttp.test_utils import TestClient, TestServer

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / "dowloud-materials"),
                str(ROOT / "bilibili-materials/.agents/skills/bilibili/scripts")]
import library
import server

spec = importlib.util.spec_from_file_location("viewer", ROOT / "bilibili-materials/server.py")
viewer = importlib.util.module_from_spec(spec)
spec.loader.exec_module(viewer)
BV = "BV0000000001"


class Launchers(unittest.TestCase):
    def test_start_and_reopen(self):
        # Simulate both the browser and the CLI. No real desktop or service.
        for path, port in [("bilibili-materials/启动棠爬-B站.sh", 18765),
                           ("dowloud-materials/启动.sh", 18766)]:
            with self.subTest(path=path), tempfile.TemporaryDirectory() as d:
                folder = Path(d) / "目录 空格"
                (folder / ".venv/bin").mkdir(parents=True)
                shutil.copy(ROOT / path, folder / "启动.sh")
                shortcut = Path(d) / "link"
                shortcut.symlink_to(folder / "启动.sh")
                for file, script in [("curl", 'exit "$PROBE"'), ("xdg-open", 'echo "open $1"'),
                                     (".venv/bin/python", 'echo "start $*"')]:
                    exe = folder / file
                    exe.write_text("#!/bin/sh\n" + script + "\n")
                    exe.chmod(0o755)
                for probe, expected in [("0", f"open http://127.0.0.1:{port}/"), ("1", "start server.py --open")]:
                    output = subprocess.check_output(["bash", shortcut], cwd=d, text=True,
                                                     env={"PATH": f"{folder}:/usr/bin:/bin", "PROBE": probe})
                    self.assertEqual(output.strip(), expected)


class Services(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.enterContext(patch.object(server, "LIBRARY", self.root))
        self.enterContext(patch.object(viewer, "ROOT", self.root))

    async def client(self, service):
        client = TestClient(TestServer(service.make_app()), headers={
            "Host": f"127.0.0.1:{service.port}", "X-Tang-Client": "web", "Origin": service.origin})
        return await self.enterAsyncContext(client)

    async def test_config_inspect_and_status(self):
        (self.root / "索引.jsonl").write_text('{"topic":"色卡"}\n{}\n{"topic":"场景"}\n')
        c = await self.client(server.Downloads())
        self.assertEqual((await c.get("/")).status, 200)
        self.assertEqual((await c.get("/shared/common.js")).status, 200)
        self.assertEqual(await (await c.get("/api/status")).json(), {"status": "idle"})
        config = await (await c.get("/api/config")).json()
        self.assertCountEqual(config["topics"], ["色卡", "场景"])
        info = await (await c.post("/api/inspect", json={"link": BV + ":2"})).json()
        self.assertEqual(info, dict(key=BV, page=2, site="B站", library=True))
        self.assertEqual((await c.post("/api/inspect", json={})).status, 400)
        self.assertEqual((await c.post("/api/open", json={})).status, 409)

    async def test_one_job_at_a_time(self):
        app = server.Downloads()
        c = await self.client(app)
        gate = asyncio.Event()

        async def worker(args):
            await gate.wait()
            app.state = {"status": "done", "path": str(self.root / "example.mp4")}

        with patch.object(app, "worker", worker):
            data = {"link": BV + ":2", "folder": str(self.root)}
            accepted = await c.post("/api/download", json=data)
            self.assertEqual(accepted.status, 202)
            job = (await accepted.json())["job"]
            refused = await c.post("/api/download", json=data)
            self.assertEqual(refused.status, 409)
            self.assertIn("未提交", (await refused.json())["message"])
            current = await (await c.get("/api/status")).json()
            self.assertEqual((current["status"], current["job"]), ("running", job))
            gate.set()
            await asyncio.wait_for(app.task, 2)
            result = await (await c.get("/api/status")).json()
            self.assertEqual((result["status"], result["job"]), ("done", job))
            next_job = await (await c.post("/api/download", json=data)).json()
            await asyncio.wait_for(app.task, 2)
            self.assertNotEqual(job, next_job["job"])
            with patch.object(asyncio, "create_subprocess_exec") as launch:
                self.assertEqual((await c.post("/api/open", json={"job": job})).status, 409)
                launch.assert_not_called()
                launch.return_value.wait.return_value = 0
                self.assertEqual((await c.post("/api/open", json={"job": next_job["job"]})).status, 200)
                launch.assert_awaited_once_with("xdg-open", str(self.root))

    async def test_saved_with_catalog_warning(self):
        app = server.Downloads()
        events = [dict(path="视频/试片.mp4", title="试片"),
                  dict(warning="入库已保存，页面更新失败", error="模拟错误"),
                  dict(added=1, existing=0, failed=0)]
        lines = "\n".join(map(json.dumps, events))
        await app.worker([sys.executable, "-c", f"print({lines!r})"])
        self.assertEqual(app.state["status"], "done")
        self.assertEqual(app.state["path"], str(self.root / events[0]["path"]))
        self.assertEqual(app.state["warning"], events[1]["warning"])

    async def test_read_only_catalog(self):
        (self.root / "assets").mkdir()
        (self.root / "视频").mkdir()
        name = "视频/试片.mp4"
        (self.root / name).write_bytes(b"sample")
        (self.root / "assets/videos.js").write_text("const catalog = " + json.dumps([dict(path=name)]) + ";")
        c = await self.client(viewer.Library())
        self.assertEqual(await (await c.get("/" + name)).read(), b"sample")
        self.assertEqual((await c.get("/视频/未登记.mp4")).status, 404)


class Catalog(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.enterContext(patch.multiple(library, ROOT=root, VIDEOS=root / "视频", INDEX=root / "索引.jsonl"))
        library.VIDEOS.mkdir()
        self.movie = library.VIDEOS / "试片.mp4"
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "color=s=320x180:d=0.2",
                        "-c:v", "libx264", str(self.movie)], check=True)
        row = dict(bvid=BV, page=2, path="视频/试片.mp4", saved="2026-01-01", seconds=.2)
        library.INDEX.write_text(json.dumps(row))

    def test_existing_limit(self):
        args = argparse.Namespace(videos=[(BV, 2)], topic="测试", height=100, limit=1)
        before = self.movie.read_bytes(), library.INDEX.read_bytes()
        with patch.object(library, "emit") as emit, patch.object(library, "fetch") as fetch:
            self.assertEqual(library.download(args), 1)
            self.assertIn("高度", emit.call_args_list[0].args[0]["error"])
            args.height = 180
            self.assertEqual(library.download(args), 0)
            self.assertEqual(emit.call_args.args[0]["existing"], 1)
            fetch.assert_not_called()
        self.assertEqual(before, (self.movie.read_bytes(), library.INDEX.read_bytes()))

    def test_rotated_existing_file(self):
        rotated = library.VIDEOS / "带旋转.mp4"
        subprocess.run(["ffmpeg", "-v", "error", "-display_rotation:v:0", "90", "-i", str(self.movie),
                        "-c", "copy", str(rotated)], check=True)
        relative = rotated.relative_to(library.ROOT)
        library.check_existing(relative, 180)
        with self.assertRaisesRegex(ValueError, "高度"):
            library.check_existing(relative, 179)

    def test_append_to_complete_row_without_newline(self):
        args = argparse.Namespace(videos=[(BV, 3)], topic="测试", height=180, limit=1)
        row = dict(bvid=BV, page=3, path="视频/另一条.mp4", saved="2026-01-01", seconds=.2)
        with patch.object(library, "emit"), patch.object(library, "fetch", return_value=row), \
                patch.object(library, "public_comments", return_value=[]):
            self.assertEqual(library.download(args), 0)
        lines = library.INDEX.read_text().splitlines()
        self.assertEqual([json.loads(line)["page"] for line in lines], [2, 3])

    def test_index_uses_jsonl_line_boundaries(self):
        row = json.loads(library.INDEX.read_text())
        # Old entries may store the part as a decimal string. U+2028 in a
        # title is valid JSON data, not a new line in the JSONL stream.
        row.update(page="2", title="第一行\u2028第二行")
        library.INDEX.write_text(json.dumps(row, ensure_ascii=False) + "\n")
        self.assertEqual(library.current(), {(BV, 2): row["path"]})
        self.assertEqual(library.write_catalog(), 1)
        script = (library.ROOT / "assets/videos.js").read_text()
        entry, = json.loads(script.removeprefix("const catalog = ").removesuffix(";\n"))
        self.assertEqual(entry["title"], row["title"])
        self.assertEqual(entry["key"], BV + ":2")

    def test_damaged_index_prevents_new_download(self):
        args = argparse.Namespace(videos=[(BV, 3)], topic="测试", height=180, limit=1)
        first = library.INDEX.read_bytes()
        for bad in (b"{}", b"null", b"{", b'{"page": "?"}', b"\xff"):
            with self.subTest(bad=bad), patch.object(library, "fetch") as fetch:
                before = first + b"\n" + bad + b"\n"
                library.INDEX.write_bytes(before)
                with self.assertRaisesRegex(ValueError, "索引.*第 2 行"):
                    library.download(args)
                fetch.assert_not_called()
                self.assertEqual(library.INDEX.read_bytes(), before)


if __name__ == "__main__":
    unittest.main()
