"""Read only one public Bilibili page and its metadata. Never request a media CDN."""
from pathlib import Path
import json
import sys
import tempfile
from urllib.parse import urlsplit

sys.path.insert(0, sys.argv[1])
import bridge
import download

class Inspected(Exception):
    pass

class MetadataOnly(download.YoutubeDL):
    def urlopen(self, req):
        u=urlsplit(req if isinstance(req,str) else req.url)
        if u.hostname not in {'www.bilibili.com','api.bilibili.com','api.bilibili.tv','api.bilibili.cn'}:
            raise ValueError('只允许站点元数据主机。')
        if u.path.endswith(('.m4s','.aac','.flv','.mp3','.mp4','.m4a','.ts','.webm')):
            raise ValueError('仅允许元数据查询。')
        return super().urlopen(req)

    def extract_info(self, url, *args, **kwargs):
        info=super().extract_info(url,download=False)
        if "entries" in info:
            info=next(i for i in info["entries"] if i)
        formats=info.get('requested_formats') or [info]
        result={'formatCount':len(info.get('formats',[])),
                'parts':len(formats),'video':any(f.get('vcodec') not in (None,'none') for f in formats),
                'height':info.get('height'), 'audio':any(f.get('acodec') not in (None,'none') for f in formats)}
        print(json.dumps(result))
        raise Inspected

post=bridge.parse(sys.argv[2])
assert post.site=='B站'
download.YoutubeDL=MetadataOnly
with tempfile.TemporaryDirectory() as folder:
    try:
        download.extract(post,Path(folder),1080,lambda _:None)
    except Inspected:
        assert not list(Path(folder).iterdir())
    except Exception as exc:
        print(json.dumps({'error':download.explain(exc)[:100]}))
