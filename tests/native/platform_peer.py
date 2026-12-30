"""Offline site responses. Embedded only in the dedicated fault-test executable.

Keep the real Python URL parser, identity and stream checks, bridge framing, and
the full Rust collection pipeline. No user credentials or network access.
"""
import json,sys,time,shutil,socket
from pathlib import Path
folder=Path(sys.argv[1])
sys.path.insert(0,str(Path(sys.argv[2]).parent))
def denied(*_a,**_kw):
    raise AssertionError("network disabled during platform regression")
cfg=json.loads((folder/'peer.json').read_text())
if "port" in cfg:
    port=int(cfg['port'])
    _connect=socket.socket.connect
    _resolve=socket.getaddrinfo
    def connect(sock,dest):
        if not isinstance(dest,tuple) or dest[:2]!=('127.0.0.1',port):denied()
        return _connect(sock,dest)
    def resolve(host,number,*args,**kwargs):
        if host!='127.0.0.1' or int(number)!=port:denied()
        return _resolve(host,number,*args,**kwargs)
    socket.socket.connect=connect
    socket.getaddrinfo=resolve
else:
    socket.create_connection=socket.getaddrinfo=socket.socket.connect=denied
import bridge
import download
data=json.load(sys.stdin)
assert not data.get('account')
def trace(**row):
    with (folder/'trace.jsonl').open('a') as log:print(json.dumps(row,ensure_ascii=False),file=log)
def extract(post,dest,height,progress,account=None):
    key=post.key+':'+str(post.page)
    trace(op='download',key=key,height=height)
    if key in cfg.get('limited',[]):raise ValueError('站点限流')
    if key in cfg.get('failed',[]):raise ValueError('作品不可用')
    if key in cfg.get('slow',[]):time.sleep(15)
    entry=cfg['media'][key]
    file=dest/'item.mp4'
    shutil.copyfile(folder/entry['asset'],file)
    return file,dict(id=entry.get('redirect',post.key+'_p'+str(post.page)),title=entry['title'],
                     uploader='本地离线样本',acodec='aac',height=height)
async def query(data):
    if data.get('commentsOnly'):return [dict(comments=[])]
    q=data['query']
    text=q.get('query','')
    trace(op='query',query=text)
    if text in cfg.get('limited',[]):raise ValueError('站点限流')
    out=[]
    for key in cfg['lists'].get(text,[])[:q.get('limit',8)]:
        entry=cfg['media'][key]
        bv,page=key.split(':')
        out.append(dict(bvid=bv,page=int(page),title=entry['title'],author='离线样本',
                        url=f'https://www.bilibili.com/video/{bv}/?p={page}'))
    return out
if "port" in cfg:
    from yt_dlp.extractor.bilibili import BiliBiliIE
    def local_streams(self,url):
        post=bridge.parse(url)
        trace(op='transfer',key=post.key+':'+str(post.page))
        return dict(id=post.key+'_p'+str(post.page),bvid=post.key,uploader='本地作者',duration=2.4,title='真实传输样片',
          formats=[dict(format_id='v1',url=f'http://127.0.0.1:{port}/video.mp4',ext='mp4',vcodec='avc1.42001E',acodec='none',height=180,width=320),
                   dict(format_id='a1',url=f'http://127.0.0.1:{port}/audio.m4a',ext='m4a',vcodec='none',acodec='mp4a.40.2')])
    BiliBiliIE._real_extract=local_streams
else:
    download.extract=extract
bridge.query=query
try:bridge.send(ok=True,data=bridge.main(data))
except Exception as ex:bridge.send(ok=False,error=str(ex))
