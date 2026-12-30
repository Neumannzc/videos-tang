"""Offline checks, with synthetic media and publicly documented URL shapes."""
import asyncio
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from yt_dlp.extractor import gen_extractor_classes

import download
import server
import sources

BILI = "https://www.bilibili.com/video/BV114h96GEyq/?spm_id_from=share&vd_source=abc"
DY = "https://www.douyin.com/jingxuan?modal_id=7705625910497594662"


class Links(unittest.TestCase):
    def test_platforms(self):
        samples = {
            "B站": (BILI, "BiliBili"),
            "抖音": (DY, "Douyin"),
            "小红书": ("https://www.xiaohongshu.com/explore/6411cf99000000001300b6d9", "XiaoHongShu"),
            "微博": ("https://weibo.com/123456/Abcde", "Weibo"),
            "西瓜视频": ("https://www.ixigua.com/6996881461559165471", "Ixigua"),
            "TikTok": ("https://www.tiktok.com/@demo/video/7234567890123456789", "TikTok"),
            "Instagram": ("https://www.instagram.com/reel/ABCDEFG1/", "Instagram"),
            "X": ("https://x.com/name/status/123456789", "Twitter"),
            "Facebook": ("https://www.facebook.com/watch/?v=123456", "Facebook"),
            "Reddit": ("https://www.reddit.com/r/example/comments/abc123/title/", "Reddit"),
            "Pinterest": ("https://www.pinterest.com/pin/12345678/", "Pinterest"),
            "Tumblr": ("https://hello.tumblr.com/post/1234567/title", "Tumblr"),
            "YouTube": ("https://youtu.be/1234567890a", "Youtube"),
            "SoundCloud": ("https://soundcloud.com/demo/example", "Soundcloud"),
            "Vimeo": ("https://vimeo.com/123456", "Vimeo"),
        }
        self.assertEqual(set(samples) | {"快手"}, set(sources.SITES))
        extractors = list(gen_extractor_classes())
        for name, (url, ie) in samples.items():
            with self.subTest(name=name):
                post = sources.parse(url)
                self.assertEqual(post.site, name)
                self.assertEqual(next(e.ie_key() for e in extractors if e.suitable(post.url)), ie)

    def test_canonical(self):
        post = sources.parse(BILI + "&p=2")
        self.assertEqual(post, sources.parse("BV114h96GEyq:2"))
        self.assertEqual(post.url, "https://www.bilibili.com/video/BV114h96GEyq/?p=2")
        self.assertEqual(sources.parse("复制分享 " + DY + " 打开抖音").url,
                         "https://www.douyin.com/video/7705625910497594662")
        self.assertIn("xsec_token=abc", sources.parse(
            "https://www.xiaohongshu.com/discovery/item/123abc?xsec_token=abc").url)

    def test_reject(self):
        for url in ("https://douyin.com.example.net/", "https://evil@douyin.com/video/123456",
                    "http://localhost/", BILI + "&p=1&p=2", BILI + "&p=0", DY + " " + BILI,
                    "https://www.youtube.com/playlist?list=a", "file:///tmp/a.mp4", ""):
            with self.subTest(url=url), self.assertRaises(ValueError):
                sources.parse(url)
        for data in ({"link": DY, "topic": "test"}, {"link": BILI, "topic": "../test"},
                     {"link": DY, "folder": "./relative"}, {"link": DY, "folder": False}):
            with self.assertRaises(ValueError):
                server.command(data)

    def test_douyin_exact_item(self):
        post = sources.parse(DY)
        video = {"play_addr": {"url_list": ["https://aweme.snssdk.com/playwm/?a=1"]}}
        items = [{"aweme_id": "01234", "video": video}, {"aweme_id": post.key, "video": video}]
        def fixture(*args, **kwargs):
            data = {"loaderData": {"p": {"videoInfoRes": {"item_list": items}}}}
            return "window._ROUTER_DATA = " + json.dumps(data) + ";</script>"
        with patch.object(sources, "page", fixture):
            self.assertEqual(sources.douyin(post)["id"], post.key)
            items.pop()
            self.assertIsNone(sources.douyin(post))

    def test_kuaishou(self):
        post = sources.parse("https://www.kuaishou.com/short-video/3abc")
        url = "https://test.kwimgs.com/movie.mp4"
        data = {"defaultClient": {"Video:3abc": {"photoUrl": url}}}
        with patch.object(sources, "page", return_value="window.__APOLLO_STATE__=" + json.dumps(data)):
            self.assertEqual(sources.kuaishou(post)["url"], url)
        with patch.object(sources, "page", return_value='<meta property="og:video" content="http://localhost/x">'):
            self.assertIsNone(sources.kuaishou(post))

    def test_short(self):
        with patch.object(sources, "page", return_value=sources.parse(DY)):
            self.assertEqual(sources.resolve(sources.parse("https://v.douyin.com/demo/")), sources.parse(DY))

    def test_separate_library(self):
        _, args = server.command({"link": BILI, "topic": "分类"})
        self.assertIn(server.HELPER, args)
        _, args = server.command({"link": BILI, "folder": "/tmp/example"})
        self.assertNotIn(server.HELPER, args)
        self.assertIn(Path("/tmp/example"), args)


class Files(unittest.TestCase):
    def test_bili_identity_and_part(self):
        bvid = "BV114h96GEyq"
        post = sources.parse(bvid + ":2")
        for meta in ({"id": bvid + "_p2"}, {"id": bvid, "page": 2}, {"bvid": bvid, "page": "2"}):
            self.assertEqual(download.verified_identity(post, meta), (bvid, 2))
        self.assertEqual(download.verified_identity(sources.parse(bvid), {"id": bvid}), (bvid, 1))
        for meta in ({"id": bvid + "_p3"}, {"id": bvid}, {"id": bvid + "_p2", "page": 1},
                     {"id": bvid + "_p2", "bvid": "BV0000000001"}, {"id": "BV0000000001_p2"},
                     {"id": bvid + "_p2_other"}, {"page": 2}, {}):
            with self.subTest(meta=meta), self.assertRaisesRegex(ValueError, "分 P"):
                download.verified_identity(post, meta)

    def test_bili_wrong_part_is_not_published(self):
        def wrong_part(*args):
            file, info = self.make_file(*args)
            return file, dict(info, id="BV114h96GEyq_p3")
        with tempfile.TemporaryDirectory() as root, patch.object(download, "extract", wrong_part):
            with self.assertRaisesRegex(ValueError, "分 P"):
                download.download("BV114h96GEyq:2", Path(root))
            self.assertEqual(list(Path(root).iterdir()), [])

    def make_file(self, post, temp, height, progress):
        path = temp / "media.mp4"
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                        "testsrc2=size=320x180:duration=1", "-c:v", "libx264", str(path)], check=True)
        return path, dict(title="../测试 / 标题", duration=1, id="demo")

    def test_existing_audio_cannot_replace_video(self):
        with tempfile.TemporaryDirectory() as root, patch.object(download, "extract", self.make_file):
            file = Path(root) / (sources.parse(DY).prefix + " - 旁白.wav")
            subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "anullsrc", "-t", "1", str(file)], check=True)
            self.assertEqual(download.download(DY, Path(root))["status"], "done")
            self.assertEqual(download.download(DY, Path(root))["height"], 180)
            self.assertTrue(file.is_file())

    def test_finish_duplicate_and_web(self):
        with tempfile.TemporaryDirectory() as root, patch.object(download, "extract", self.make_file):
            out = Path(root) / "目标 目录"
            item = download.download(DY, out)
            path = Path(item["path"])
            self.assertEqual(path.parent, out)
            self.assertEqual(item["height"], 180)
            self.assertEqual(item["status"], "done")
            app = server.Downloads()
            _, args = server.command({"link": DY, "folder": str(out)})
            asyncio.run(app.worker(args))
            self.assertEqual(app.state["status"], "existing")
            self.assertEqual(app.state["path"], str(path))
            self.assertEqual(list(out.iterdir()), [path])

    def test_bad_media_is_not_committed(self):
        with tempfile.TemporaryDirectory() as root, patch.object(download, "extract", self.make_file):
            out = Path(root)
            with self.assertRaises(ValueError):
                download.download(DY, out, height=100)
            self.assertEqual(list(out.iterdir()), [])


if __name__ == "__main__":
    unittest.main()
