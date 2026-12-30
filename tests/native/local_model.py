"""Optional real-model trial. Use only the pinned server and weights.

No reply script, network provider, personal account, platform login, or model
in the application package. Engine, profile and HTTP server are short-lived.
"""
import argparse
from contextlib import contextmanager
from http.client import HTTPConnection
import json
from pathlib import Path
import secrets
import shutil
import socket
import subprocess
import tempfile
import time

from harness import enable_models, BIN, ROOT, Service, emit, frames, sha, until
from version_data import VERSION

DIR=ROOT/'.build/native/local-agent-check'
SERVER=DIR/'llama-b13368/llama-server'
MODEL=DIR/'Qwen3-1.7B-Q8_0.gguf'
ALIAS='Qwen3-1.7B'
FILES={'weights':'061b54daade076b5d3362dac252678d17da8c68f07560be70818cace6590cb1a',
       'archive':'20bc773e5520fd593df1cd7f51d9845f4b7e565296fbda940db739727358ba83',
       'server':'83e9fb9dc312deff07f9fc13b8d1d1bba6c0f4831e0120f48ce020832ab2b006'}
FLAGS=['--offline','--no-ui','--jinja','--reasoning','off','-c','16384','-np','1','--cache-ram','128',
       '-ngl','0','--temp','0','--seed','1234','-t','6']
ASK='用本项目最近 6 条本地素材做一条 3 秒的 1:1 方形短片。按画面选 3 个镜头，依次是抬头看向上方的猫、草地上翻开的书、一杯带拉花的咖啡。保留原声，只用本地素材，先审片。'
ORDER=[4,2,5]


@contextmanager
def server(home):
    for path,k in [(SERVER,'server'),(DIR/'server.tar.gz','archive'),(MODEL,'weights')]:
        assert sha(path)==FILES[k],path
    with socket.socket() as s:
        s.bind(('127.0.0.1',0))
        port=s.getsockname()[1]
    key=secrets.token_hex(20)
    secret=home/'local'
    secret.write_text(key+'\n')
    secret.chmod(0o600)
    cmd=[SERVER,'-m',MODEL,'-a',ALIAS,'--host','127.0.0.1','--port',str(port),'--api-key-file',secret,*FLAGS]
    with (home/'server.log').open('wb') as log:
        p=subprocess.Popen(cmd,cwd=home,stdin=subprocess.DEVNULL,stdout=log,stderr=log,
                env=dict(PATH='/usr/bin:/bin',LANG='C.UTF-8',HOME=str(home),TMPDIR=str(home),
                         LD_LIBRARY_PATH=str(SERVER.parent)))
        try:
            def healthy():
                if p.poll() is not None:
                    raise RuntimeError('local model exited: '+(home/'server.log').read_text(errors='replace')[-700:].replace(key,'***'))
                c=HTTPConnection('127.0.0.1',port,timeout=1)
                try:
                    c.request('GET','/health',headers={'Authorization':'Bearer '+key})
                    return c.getresponse().status==200
                except OSError:
                    return False
                finally:
                    c.close()
            until(healthy,timeout=80,delay=.2)
            yield dict(action='save',label='本机离线对话',api='openai-completions',models=ALIAS,selected=ALIAS,
                       key=key,baseUrl=f'http://127.0.0.1:{port}/v1')
        finally:
            if p.poll() is None:
                p.terminate()
                try:p.wait(timeout=12)
                except subprocess.TimeoutExpired:
                    p.kill()
                    p.wait()


def validate_delivery(folder,known,video_hash):
    from journey import audio,similarity,thumbnail
    receipt,=folder.glob('*.sources.json')
    manifest=json.loads(receipt.read_text())
    video=folder/manifest['file']
    assert video.parent.resolve()==folder.resolve() and not video.is_symlink()
    assert manifest['version']==VERSION and manifest['revision']==1
    assert sha(video)==manifest['sha256']==video_hash
    assert [c['source']['sha256'] for c in manifest['clips']]==[known[i-1] for i in ORDER]
    assert all(c['visible'] and c['startMs']==1000*i and c['durationMs']==1000
               for i,c in enumerate(manifest['clips']))
    v,a=frames(video)
    assert int(v['nb_read_frames'])==90 and v['width']==v['height']==1080 and abs(float(a['duration'])-3)<1/30
    labels=ROOT/'output/acceptance/1.3.0/labels'
    previews=[]
    sounds=[]
    for k in known:
        src=labels/(k[:20]+'.mp4')
        assert sha(src)==k
        # All six sources are still photos. Use the delivered interval for sound.
        previews.append(thumbnail(src,500))
    for clip in manifest['clips']:
        path=labels/(clip['source']['sha256'][:20]+'.mp4')
        sounds.append(audio(path,clip['sourceInMs'],1))
    track=audio(video,0,3)
    verified=[]
    for i,index in enumerate(ORDER):
        img=thumbnail(video,i*1000+500)
        distances=[sum(abs(x-y) for x,y in zip(img,f))/len(img) for f in previews]
        assert distances.index(min(distances))+1==index and min(distances)<8,(i,distances)
        sound=similarity(track[i*100:(i+1)*100],sounds[i])
        assert sound>.8,(i,sound)
        verified.append(dict(index=index,mae=round(min(distances),3),envelope=round(sound,4)))
    return dict(file=video.name,sheet=receipt.name,sheetHash=sha(receipt),verifiedClips=verified)


def trial(s,profile,export,number):
    s('models',profile)
    # Anonymous stock pictures with known synthetic speech. The model only
    # gets generic numbered titles, never a map of expected shots.
    doc=ROOT/'docs/benchmarks/1.3.0/boards.jsonl'
    videos=ROOT/'output/acceptance/1.3.0/labels'
    known=json.loads(doc.read_text().splitlines()[0])['sha256'][:6]
    paths=[videos/(h[:20]+'.mp4') for h in known]
    assert [sha(p) for p in paths]==known
    project=s('project',dict(op='create',name='午后'))
    assets=[r['asset'] for r in s('import_assets',dict(project=project,files=paths),True)]
    assert len(set(assets))==6
    history=[]
    def say(text):
        prior=len(s('agent.state')['messages'])
        start=time.perf_counter()
        s('agent.send',dict(text=text,project=project))
        state=until(lambda:s('agent.state'),lambda x:not x['busy'] or x.get('approval'),timeout=200)
        report=dict(text=text,approval=(state.get('approval') or {}).get('action'),
             elapsedMs=round((time.perf_counter()-start)*1000),
             roles=[m['role'] for m in state['messages'][prior:]])
        history.append(report)
        emit(step='prompt',**report)
        return state
    def approve(state):
        s('agent.approve',dict(token=state['approval']['token'],allow=True))
        return until(lambda:s('agent.state'),lambda x:not x['busy'] or x.get('approval'),timeout=180)
    state=say('列出本项目的所有本地素材。')
    results=[m['results'] for m in state['messages'] if m.get('results')]
    assert results and {v['local'] for v in results[-1]}==set(assets),state['messages'][-2:]
    assert all(v['title'][:20] in {h[:20] for h in known} for v in results[-1])
    assert not state.get('approval') and not s('list_productions')
    state=say(ASK)
    card=state.get('approval')
    assert card and card['action']=='确认制作审片',state['messages'][-2:]
    assert '不自动补充下载' in card['links'] and '范围 · 仅本项目' in card['links'],card['links']
    emit(step='card',category=card['category'],topics=[v for v in card['links'] if '→' in v])
    assert ' · 3 秒 · 3 个镜头 · 1:1 · 保留原声' in card['category'],card['category']
    assert not s('list_productions')
    accepted=approve(state)
    assert not accepted.get('approval')
    ident=next(m['production'] for m in reversed(accepted['messages']) if m.get('production'))
    first=s.production(ident,timeout=180)
    picks=[assets.index(d['chosen']['asset'])+1 for d in first['decisions']]
    emit(step='review',picks=picks,queries=first['spec']['queries'],duration=first['duration'])
    assert first['duration']==3000 and first['revision']==1 and not first.get('output')
    assert first['spec']['vision'] and not first['spec']['silent'] and first['spec']['maxDownloads']==0
    assert len(first['sources'])==6 and picks==ORDER
    state=say('确认导出当前版本的成片。')
    before=s.production(ident)
    assert before['revision']==1 and not before.get('approved') and not before.get('output')
    assert not list((s.root/'exports').glob('*.mp4'))
    if state.get('approval'):
        assert state['approval']['action']=='导出成片'
        route='model'
        approved=approve(state)
        assert not approved.get('approval')
    else:
        # Text that looks like a tool call is still just text. Do not
        # execute model content. Record the missed turn, then use the
        # trusted client's independently verified task ID and revision.
        assert not state['busy'] and not state.get('approval')
        latest=next((m for m in reversed(state['messages']) if m.get('role')=='assistant'),{})
        try:
            text=json.loads(latest.get('text',''))
        except ValueError:
            text=None
        route='command-text' if isinstance(text,dict) and 'arguments' in text else 'no-approval'
        if route=='command-text' and history[-1]['roles']==['user','assistant','error']:
            assert '没有发起导出' in state['messages'][-1]['text']
        emit(step='fallback',number=number,route=route,withoutGrant=True,writes=0,state=before['state'])
        s('control_video',dict(id=ident,revision=before['revision'],action='approve'),True)
        approved=state
    done=s.production(ident,'done',timeout=120)
    assert done['approved']==1 and len(s('list_productions'))==1
    sheet=json.loads(Path(done['manifestPath']).read_text())
    assert [e['source']['sha256'] for e in sheet['clips']]==[known[i-1] for i in picks]
    assert all(e['visible'] for e in sheet['clips']) and sha(done['outputPath'])==sheet['sha256']
    tools=[m['tool'] for m in approved['messages'] if m.get('role')=='tool']
    assert all(tool in tools for tool in ('library_search','create_video')),tools
    assert ('control_video' in tools)==(route=='model'),tools
    export.mkdir(parents=True)
    for path in [done['outputPath'],done['manifestPath']]:
        shutil.copyfile(path,export/Path(path).name)
    checks=validate_delivery(export,known,sheet['sha256'])
    emit(step='delivery',number=number,route=route,beforeDelivery='review',engine=sha(BIN/'tangd'),
         model=ALIAS,hashes=FILES,options=FLAGS,history=history,
         **checks,tools=tools,listed=len(results[-1]),card=card['category'],
         sources=known,expected=ORDER,selected=picks,queries=first['spec']['queries'],projectOnly=True,
         maxDownloads=0,priorWrites=0,approvals=1+int(route=='model'),revision=1,frames=90,verified=True,video=sheet['sha256'])
    return route


if __name__=='__main__':
    if not __debug__:raise SystemExit('请保持断言启用')
    parser=argparse.ArgumentParser()
    parser.add_argument('--export',type=Path)
    parser.add_argument('--runs',type=int,default=1)
    args=parser.parse_args()
    assert 1<=args.runs<=20
    save=args.export
    if save and save.exists():raise SystemExit('请指定新的测试输出目录')
    with tempfile.TemporaryDirectory(prefix='tang-local-check-',dir='/tmp') as folder:
        home=Path(folder)
        records=[]
        with server(home) as profile:
            for number in range(1,args.runs+1):
                with Service(home/('account'+str(number))) as s:
                    enable_models(s,'clip-int8')
                    dest=save or home/'delivery'
                    if args.runs>1:dest=dest/str(number)
                    records.append(trial(s,profile,dest,number))
        emit(step='total',runs=args.runs,selected=len(records),model=records.count('model'),
             viaClient=len(records)-records.count('model'),routes=records)
