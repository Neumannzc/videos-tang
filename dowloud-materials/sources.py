"""Parse a single shared post. Never treat arbitrary user input as a media URL."""
from dataclasses import dataclass
from html.parser import HTMLParser
import json
import re
from urllib.parse import parse_qs, urljoin, urlsplit

import requests

SITES = {
    "B站": ("bilibili.com", "b23.tv", "bili2233.cn"),
    "抖音": ("douyin.com", "iesdouyin.com"),
    "快手": ("kuaishou.com", "chenzhongtech.com", "gifshow.com"),
    "小红书": ("xiaohongshu.com", "xhslink.com"),
    "微博": ("weibo.com", "weibo.cn", "t.cn"),
    "西瓜视频": ("ixigua.com",),
    "TikTok": ("tiktok.com",),
    "Instagram": ("instagram.com",),
    "X": ("twitter.com", "x.com"),
    "Facebook": ("facebook.com", "fb.watch"),
    "Reddit": ("reddit.com", "redd.it"),
    "Pinterest": ("pinterest.com", "pin.it"),
    "Tumblr": ("tumblr.com",),
    "YouTube": ("youtube.com", "youtu.be"),
    "SoundCloud": ("soundcloud.com",),
    "Vimeo": ("vimeo.com",),
}
SHORT = {"b23.tv", "bili2233.cn", "v.douyin.com", "v.kuaishou.com", "v.ixigua.com",
         "xhslink.com", "www.xhslink.com", "pin.it", "t.cn", "fb.watch", "on.soundcloud.com"}
BV = r"BV[A-Za-z0-9]{10}"
MOBILE = ("Mozilla/5.0 (iPhone; CPU iPhone OS 16_6 like Mac OS X) "
          "AppleWebKit/605.1.15 Version/16.6 Mobile/15E148 Safari/604.1")
DESKTOP = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/134.0.0.0 Safari/537.36"


@dataclass(frozen=True)
class Post:
    site: str
    url: str
    key: str = ""
    page: int = 1

    @property
    def prefix(self):
        if self.site == "B站":
            return f"{self.key}_p{self.page}"
        return f"{self.site}_{self.key}" if self.key else ""


def belongs(host, domains):
    return any(host == d or host.endswith("." + d) for d in domains)


def parse(text):
    if not isinstance(text, str) or len(text) > 8192:
        raise ValueError("请粘贴一条视频链接。")
    text = text.strip()
    bare = re.fullmatch(f"({BV})(?::([1-9][0-9]{{0,4}}))?", text)
    if bare:
        text = f"https://www.bilibili.com/video/{bare[1]}?p={bare[2] or 1}"
    links = re.findall(r"""https?://[^\s<>"'，。！、【】《》]+""", text, re.I)
    if len(links) != 1 or len(re.findall("https?://", text, re.I)) != 1:
        raise ValueError("每次请粘贴一条作品链接，或输入 BV 号。")
    url = links[0].rstrip("）)]}.,;；！")
    parts = urlsplit(url)
    host = parts.hostname or ""
    if ("\\" in url or parts.netloc.lower() != host or not re.fullmatch(r"[a-z0-9.-]+", host)
            or host.startswith(".") or ".." in host):
        raise ValueError("链接域名无效。")
    site = next((name for name, domains in SITES.items() if belongs(host, domains)), None)
    if not site:
        raise ValueError("暂不支持这个网站，请查看支持的平台。")
    url = parts._replace(scheme="https", fragment="").geturl()
    if host in SHORT and parts.path.strip("/"):
        return Post(site, url)
    path = parts.path.rstrip("/")
    query = parse_qs(parts.query, keep_blank_values=True)
    if site == "B站":
        match = re.fullmatch(r"/video/(" + BV + r"|av[0-9]+)", path)
        pages = query.get("p", ["1"])
        if not match or len(pages) != 1 or not re.fullmatch(r"[1-9][0-9]{0,4}", pages[0]):
            raise ValueError("请检查 B 站视频编号与分 P。")
        return Post(site, f"https://www.bilibili.com/video/{match[1]}/?p={pages[0]}",
                    match[1], int(pages[0]))
    if site == "抖音":
        match = re.fullmatch(r"/(?:share/)?(?:video|note|slides)/([0-9]+)", path)
        ids = query.get("modal_id", [match[1] if match else ""])
        if len(ids) != 1 or not re.fullmatch(r"[0-9]{5,24}", ids[0]):
            raise ValueError("请复制抖音作品链接，需含视频编号或 modal_id。")
        return Post(site, "https://www.douyin.com/video/" + ids[0], ids[0])
    if site == "快手":
        match = re.search(r"/(?:short-video|photo|f|fw/photo|s)/([A-Za-z0-9_-]+)$", path)
        key = (query.get("photoId") or [match[1] if match else ""])[0]
        if not re.fullmatch(r"[A-Za-z0-9_-]{1,80}", key):
            raise ValueError("请复制快手作品的分享链接或短视频详情页。")
        return Post(site, url, key)
    if site == "小红书":
        match = re.fullmatch(r"/(?:explore|discovery/item|user/profile/[^/]+)/([a-f0-9]+)", path)
        if match and len(match[1]) <= 64:
            url = parts._replace(scheme="https", netloc="www.xiaohongshu.com",
                                 path="/explore/" + match[1], fragment="").geturl()
            return Post(site, url, match[1])
        raise ValueError("请复制小红书单篇视频笔记链接。")
    if not path or path in ("/playlist", "/feed", "/explore") or (path == "/watch" and not query.get("v")):
        raise ValueError("请复制单条作品的页面链接。")
    if site == "西瓜视频" and re.fullmatch(r"/(?:video/)?[0-9]{1,32}", path):
        return Post(site, f"https://www.ixigua.com/{path.split('/')[-1]}/", path.split("/")[-1])
    if site == "YouTube":
        video = path[1:] if host == "youtu.be" else query.get("v", [""])[0]
        if match := re.fullmatch(r"/(?:shorts|embed|live)/([\w-]+)", path):
            video = match[1]
        if not re.fullmatch(r"[a-zA-Z0-9_-]{11}", video):
            raise ValueError("请复制 YouTube 单条视频或 Shorts 的链接。")
        return Post(site, "https://www.youtube.com/watch?v=" + video, video)
    if site == "Reddit" and host == "redd.it" and re.fullmatch(r"/[a-z0-9]{1,32}", path):
        return Post(site, "https://www.reddit.com/comments" + path, path[1:])
    return Post(site, url)


def page(post, *, short=False, agent=MOBILE):
    """Check every redirect before requesting its target. Limit HTML, never run page JS."""
    url = post.url
    with requests.Session() as client:
        client.trust_env = False
        for _ in range(7):
            with client.get(url, headers={"User-Agent": agent}, stream=True,
                            allow_redirects=False, timeout=(10, 20)) as res:
                if res.is_redirect:
                    url = urljoin(url, res.headers["Location"])
                    if urlsplit(url).scheme != "https" or re.search(r"[\s\\]", url):
                        raise ValueError("分享链接的跳转地址无效。")
                    target = parse(url)
                    if target.site != post.site:
                        raise ValueError("短链跳转到了其他网站，请复制作品页完整地址。")
                    if short and urlsplit(target.url).hostname not in SHORT:
                        return target
                    continue
                res.raise_for_status()
                if short:
                    raise ValueError("短链未跳转，请在浏览器中打开后复制作品页地址。")
                html = bytearray()
                for chunk in res.iter_content(65536):
                    html.extend(chunk)
                    if len(html) > 8 * 1024 * 1024:
                        raise ValueError("分享页过大。")
                return html.decode("utf-8", "replace")
    raise ValueError("分享链接跳转次数过多。")


def resolve(post):
    return page(post, short=True) if urlsplit(post.url).hostname in SHORT else post


def embedded(html, variable):
    for match in re.finditer(r"\b" + variable + r"\s*=\s*", html):
        try:
            return json.JSONDecoder().raw_decode(html, match.end())[0]
        except ValueError:
            pass
    return {}


def media_url(value, domains):
    if isinstance(value, str) and value.startswith(("https://", "http://")):
        p = urlsplit(value)
        if p.netloc == p.hostname and belongs(p.hostname, domains):
            return value


def douyin(post):
    share = Post(post.site, f"https://www.iesdouyin.com/share/video/{post.key}/")
    data = embedded(page(share), "_ROUTER_DATA")
    for row in data.get("loaderData", {}).values():
        info = (row or {}).get("videoInfoRes") or {}
        for item in info.get("item_list") or []:
            if str(item.get("aweme_id")) != post.key:
                continue
            video = item.get("video") or {}
            for value in (video.get("play_addr") or {}).get("url_list") or []:
                url = media_url(value, ("douyin.com", "snssdk.com", "douyinvod.com", "amemv.com"))
                if url:
                    return dict(id=post.key, url=url, ext="mp4", title=item.get("desc") or post.key,
                                uploader=(item.get("author") or {}).get("nickname"),
                                duration=(video.get("duration") or 0) / 1000,
                                http_headers={"User-Agent": MOBILE, "Referer": "https://www.iesdouyin.com/"})
    return None


class VideoTags(HTMLParser):
    def __init__(self):
        super().__init__()
        self.url = self.title = None

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "meta":
            name = attrs.get("property")
            if name in ("og:video", "og:video:url", "og:video:secure_url"):
                self.url = attrs.get("content") or self.url
            if name == "og:title":
                self.title = attrs.get("content")
        if tag == "video" and not self.url:
            self.url = attrs.get("src")


def kuaishou(post):
    html = page(post, agent=DESKTOP)
    domains = ("kwai.net", "ksapisrv.com", "kuaishou.com", "gifshow.com", "kwaicdn.com",
               "yximgs.com", "ks-cdn.com", "kwaivod.com", "kspkg.com", "kstv.com", "kwimgs.com")
    # Desktop Apollo caches and mobile share pages nest posts differently.
    for name in ("__APOLLO_STATE__", "INIT_STATE", "__INITIAL_STATE__"):
        pending = [("", embedded(html, name))]
        while pending:
            key, photo = pending.pop()
            if isinstance(photo, list):
                pending.extend(("", child) for child in photo if isinstance(child, (list, dict)))
            if isinstance(photo, dict):
                if post.key in (str(photo.get("id")), str(photo.get("photoId")), key.split(":")[-1]):
                    url = media_url(photo.get("photoUrl") or photo.get("playUrl") or photo.get("mainMvUrl"), domains)
                    if url:
                        return dict(id=post.key, title=photo.get("caption") or post.key, url=url,
                                    ext="mp4", http_headers={"Referer": post.url})
                pending.extend((k, v) for k, v in photo.items() if isinstance(v, (list, dict)))
    tags = VideoTags()
    tags.feed(html)
    url = media_url(tags.url, domains)
    if url and post.key:
        return dict(id=post.key, title=tags.title or post.key, url=url, ext="mp4",
                    http_headers={"Referer": post.url})
    return None
