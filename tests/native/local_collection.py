"""Optional real dialogue + offline platform replay with actual split HTTP streams.

Run only with the acceptance build. Only the two temporary loopback servers
(the local language model and media peer) accept requests. There is no
platform account. The test plugin rejects all other network destinations.
"""
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread
import json
import tempfile
import time

from harness import BIN, emit, ff, fixture, frames, sha, until
from local_model import ALIAS, FILES, server
from sites import site

ASK=['请在 B 站搜索城市，只列出结果。','下载第 2 条。',
     '用本项目最近 1 条本地素材做一条 2 秒的 16:9 横屏短片，只用 1 个镜头，保留原声，先审片。',
     '确认导出当前版本的成片。']


@contextmanager
def stream(folder,source):
    ff('-i',source,'-an','-c:v','copy',folder/'video.mp4','-vn','-c:a','copy',folder/'audio.m4a')
    served=[]
    class Handler(BaseHTTPRequestHandler):
        def log_message(self,*args):pass
        def do_GET(self):
            if self.path not in ['/video.mp4','/audio.m4a']:
                self.send_error(404)
                return
            file=folder/self.path[1:]
            data=file.read_bytes()
            self.send_response(200)
            self.send_header('Content-Type','audio/mp4' if file.suffix=='.m4a' else 'video/mp4')
            self.send_header('Content-Length',str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            served.append(file.name)
    with ThreadingHTTPServer(('127.0.0.1',0),Handler) as peer:
        thread=Thread(target=peer.serve_forever,daemon=True)
        thread.start()
        try:
            yield peer.server_port,served
        finally:
            peer.shutdown()
            thread.join(2)


def exercise(s,p,profile,served,selected):
    s('models',profile)
    project=s('project',dict(op='create',name='采集试验'))
    def wait():
        return until(lambda:s('agent.state'),lambda v:not v['busy'] or v.get('approval'),timeout=240)
    def say(stage):
        start=time.monotonic()
        prior=len(s('agent.state')['messages'])
        s('agent.send',dict(text=ASK[stage],project=project,confirmAI=True))
        current=wait()
        added=current['messages'][prior:]
        emit(stage=stage+1,prompt=ASK[stage],ms=round(1000*(time.monotonic()-start)),
             roles=[m['role'] for m in added],tool=[m.get('tool') for m in added if m.get('tool')],
             card=bool(current.get('approval')),streams=len(served))
        return current
    def approve(state):
        s('agent.approve',dict(allow=True,token=state['approval']['token']))
        result=wait()
        assert not result.get('approval')
        return result

    state=say(0)
    assert not state.get('approval') and p.trace('query')==['城市'] and not served,p.trace('query')
    results=next(m['results'] for m in state['messages'] if m.get('results'))
    assert len(results)==3 and [r['page'] for r in results]==[1,2,1]
    assert results[1]['bvid']==selected.split(':')[0]
    state=say(1)
    card=state.get('approval') or {}
    assert card.get('titles')==[results[1]['title']] and len(card['links'])==1
    assert results[1]['bvid'] in card['links'][0] and not served and not s('task_status')
    approve(state)
    jobs=until(lambda:s('task_status'),lambda jobs:jobs and all(j['state'] not in ('queued','running') for j in jobs))
    assert len(jobs)==1 and jobs[0]['state']=='done'
    assert sorted(served)==['audio.m4a','video.mp4'] and p.trace('transfer')==[selected]
    library=s('library_search',dict(project=project))
    assert len(library)==1 and library[0]['page']==2
    asset=library[0]['id']
    entry=next(v for v in s('snapshot')['lib']['assets'] if v['id']==asset)
    assert entry['audio'] and entry['width']==320 and entry['height']==180
    emit(step='collected',rows=len(results),selected=2,page=2,streams=sorted(served),jobs=1,projectAssets=1,
         actualMux=True,hash=entry['sha'],beforeApproval=0)
    state=say(2)
    card=state.get('approval') or {}
    assert card.get('action')=='确认制作审片' and not s('list_productions'),state['messages'][-2:]
    assert '不自动补充下载' in card['links'] and '范围 · 仅本项目' in card['links']
    assert ' · 2 秒 · 1 个镜头 · 16:9 · 保留原声' in card['category'],card['category']
    accepted=approve(state)
    pid=next((m['production'] for m in reversed(accepted['messages']) if m.get('production')),None)
    assert pid,(card['category'],card['links'],accepted['messages'][-2:])
    first=s.production(pid)
    assert first['duration']==2000 and len(first['sources'])==1
    assert first['sources'][0]['asset']==asset and first['spec']['maxDownloads']==0
    assert not first['spec']['silent'] and not first['spec']['vision'] and not first.get('output')
    state=say(3)
    assert (state.get('approval') or {}).get('action')=='导出成片',state['messages'][-2:]
    before=s.production(pid)
    assert before['revision']==1 and not before.get('approved') and not before.get('output')
    assert not list((s.root/'exports').glob('*.mp4'))
    accepted=approve(state)
    done=s.production(pid,'done')
    path=Path(done['outputPath'])
    sheet=json.loads(Path(done['manifestPath']).read_text())
    clip,=sheet['clips']
    source=clip['source']
    assert source['sha256']==entry['sha'] and source['page']==2 and source['bvid']==selected.split(':')[0]
    assert clip['visible'] and clip['durationMs']==2000 and sha(path)==sheet['sha256']
    v,a=frames(path)
    assert int(v['nb_read_frames'])==60 and v['width']*9==v['height']*16 and abs(float(a['duration'])-2)<1/30
    assert len(served)==2 and p.trace('query')==['城市'] and len(s('list_productions'))==1
    tools=[m['tool'] for m in accepted['messages'] if m.get('role')=='tool']
    assert all(tools.count(t)==1 for t in ['bili_search','submit_download','create_video','control_video'])
    emit(step='delivered',testBuild=True,offlinePlatform=True,scriptedModel=False,engine=sha(BIN/'tangd'),
         model=ALIAS,modelSha=FILES['weights'],sources=1,page=source['page'],sourceHash=source['sha256'],
         queries=1,downloads=1,approvals=3,delivered=1,priorExports=0,tools=tools,frames=60,audioSec=float(a['duration']),
         video=sheet['sha256'],output=[v['width'],v['height']],durationMs=2000)


def run():
    with site() as (s,p), tempfile.TemporaryDirectory(prefix='tang-replay-') as home, server(Path(home)) as profile:
        src=fixture(s.folder,3,duration=2.4)
        with stream(p.folder,src) as (port,served):
            p.cfg['port']=port
            p.add(31,'城市广场','城市',clip=src)
            selected=p.add(32,'城市路口','城市',part=2,clip=src)
            p.add(33,'城市夜景','城市',clip=src)
            exercise(s,p,profile,served,selected)


if __name__=='__main__':
    if not __debug__:raise SystemExit('请保持断言启用')
    run()
