"""Tauri WebKitWebDriver scenarios. Always use a private display,
isolated XDG profile, local fixtures and test-only sound devices."""
from ui import *
from patterns import film,item,load
import sys,sqlite3,shutil,concurrent.futures as futures

def cli(w,*args,ok=True):
    p=subprocess.run([BIN/'tang-video-cli','-w',w.folder/'workspace',*args],env=w.env,capture_output=True,timeout=120)
    response=json.loads(p.stdout)
    assert bool(p.returncode)!=ok and response['ok']==ok,(args,response.get('error',''))
    return response['result'] if ok else response['error']
def root(d):return d/'workspace'
def seed(d,n=3,project=False):
    with Service(d) as s:
        files=[fixture(d,i,640,360,duration=3).rename(d/f'film{i}.mp4') for i in range(n)]
        assets=load(s,files) if files else []
        if project:
            f=film('剪辑测试',640,360)
            for n,a in enumerate(assets):item(f,a,n*2500,2500)
            return assets,s('studio.create',dict(film=f))
        return assets
def job(w,uid):
    return until(lambda:next((j for j in w.api('snapshot')['lib']['jobs'] if j['id']==uid),{}),
                 lambda j:j.get('state') in ('done','existing','cancelled','error','interrupted'))
def daily(d):
    inputfile=fixture(d,1,duration=3).rename(d/'first.mp4')
    digest=sha(inputfile)
    with UI(d,args=[inputfile]) as w:
        w.see('.welcome')
        w.shot('welcome')
        w.button('使用默认位置')
        snap=w.ready()
        folder=Path(snap['lib']['workspace'])
        assert folder.is_relative_to(d),folder
        w.see('.editor-frame')
        asset=w.api('snapshot')['lib']['assets'][0]
        assert asset['sha']==digest and sha(inputfile)==digest
        w.dismiss('editor')
        w.size(1350,870)
        w.shot('home')
        for method,params in [('shutdown',{}),('file',dict(id=asset['id'])),('import_assets',dict(files=[inputfile])),
                          ('external',dict(url='file:///tmp/test')),('studio.record',dict(path=inputfile)),
                          ('video.create_video',dict(session=uid())),('studio.render',dict(folder=str(d),rows=[])),
                          ('workspace',dict(op='fake',folder=d)),('window.flushed',dict(token=uid(),ok=True))]:
            w.deny(method,params)
        assert w.js('return !!(window.require||window.process)')==False
        key=w.js("return window.tang.url('file',arguments[0])",asset['id'])
        assert str(d) not in key and key.startswith('tangmedia://localhost/')
        good=w.async_js("""async function load(src){const i=document.createElement('img')
                return new Promise(resolve=>{i.onload=()=>resolve(true);i.onerror=()=>resolve(false);i.src=src})}
            const url=window.tang.url('thumb',arguments[0])
            return [await load(url),await load(url.replace(/localhost\\/[a-f0-9]+/,'localhost/'+'0'.repeat(32))),await load(url.replace(arguments[0],'bad'))]
            """,asset['id'])
        assert good==[True,False,False],good
        source=d/'captions.srt'
        source.write_text('1\n00:00:00,500 --> 00:00:01,150\n棠剪原生字幕\n')
        cues=w.choose('studio.importSubs',{},'导入字幕',source)
        assert cues[0]['text']=='棠剪原生字幕' and cues[0]['start']==500,cues
        for fmt in ['vtt','ass','srt']:
            path=d/('new.'+fmt)
            output=w.choose('studio.saveSubs',dict(name='native',format=fmt,cues=cues),'导出字幕',path,True)
            assert str(path)==output and '棠剪原生字幕' in path.read_text()
            again=w.choose('studio.importSubs',{},'导入字幕',path)
            assert again[0]['text']==cues[0]['text'] and abs(again[0]['start']-500)<=10
        second=fixture(d,2).rename(d/'second.mp4')
        queue=w.choose('import',dict(files=['/not-in-use']),'选择本地素材',second)
        assert len(queue)==1 and job(w,queue[0]['id'])['state']=='done'
        assert len(w.api('snapshot')['lib']['assets'])==2
        w.button('运行环境')
        w.see('.health-row')
        w.click('.health-row',1)
        w.button('测试硬件编码')
        w.wait('["编码可用","使用 CPU"].some(x=>document.body.innerText.includes(x))',timeout=40)
        w.shot('runtime')
        w.button('本地模型','.settings-frame')
        w.see('.lm-tile')
        w.shot('hardware')
        w.button('模型商店','.settings-frame')
        w.wait('document.querySelectorAll(".lm-card").length===5')
        w.shot('local-models')
        w.label('模型能力','voice')
        w.wait('document.querySelectorAll(".lm-card").length===2')
        w.button('存储与下载源','.settings-frame')
        w.label('模型默认下载源','offline')
        until(lambda:w.api('runtime.models')['settings']['source']=='offline')
        w.done()
    assert sha(inputfile)==digest
    emit(association=True,workspace=folder.name,dialogs=8,mediaAuthorization=good,restricted=9)
def storage_ui(d):
    with Service(d) as s:
        work=s.root
    db=sqlite3.connect(work/'.tang-workspace/index.sqlite')
    with db:
        for i in range(121):
            path=work/'videos-materials'/f'{i}.wav'
            path.write_bytes(f'fixture {i}'.encode())
            k=uid()
            a=dict(id=k,title=f'样本 {i}',site='本地',kind='raw',topic='测试',created=i,sha=sha(path),size=path.stat().st_size,
                   file=str(path.relative_to(work)),stamp=path.stat().st_mtime*1000,width=0,height=0,duration=1000,fps=0,audio=True,codec='pcm_s16le')
            db.execute("insert into assets values(?,?,null,?,?,0,?)",(k,a['file'],a['sha'],i,encode(a)))
    db.close()
    with UI(d,work) as w:
        assert len(w.ready()['lib']['assets'])==121
        w.dock('library')
        w.has('第 1 / 2 页')
        assert w.js('return document.querySelectorAll(".asset-card").length')==120
        w.button('下一页')
        w.has('第 2 / 2 页')
        assert w.js('return document.querySelectorAll(".asset-card").length')==1
        w.click('.asset-card [title="收藏"]')
        w.see('.asset-card [title="取消收藏"]')
        w.label('搜索素材','样本 120')
        w.has('样本 120')
        assert w.js('return document.querySelectorAll(".asset-card").length')==1
        w.done()
    emit(storage=121,secondPage=1,favorite=True,crossPage=True)
def screens(d):
    seed(d)
    with UI(d,root(d)) as w:
        w.ready()
        w.size(1420,920)
        w.api('prefs',dict(theme='light'))
        w.shot('home')
        for name in ['library','download','analyze','batch','projects','agent','settings','produce']:
            w.dock(name)
            w.see('.'+name+'-frame')
            w.shot(name)
            w.dismiss(name)
        w.api('prefs',dict(theme='dark'))
        w.size(900,640)
        w.shot('home-small')
        w.dock('settings')
        w.see('.settings-frame')
        w.layout('.settings-frame,.settings-frame .traffic')
        w.shot('settings-small')
        w.done()
    emit(screens=11,light=True,dark=True)
def run():
    groups=sys.argv[1:] or ['desktop','panels','daily','studio','gestures','reconnect','screens','storage-ui','production-ui','upgrade-ui']
    for name in groups:
        with tempfile.TemporaryDirectory(prefix='tang-ui-',dir='/tmp') as td:
            t=time.monotonic()
            emit(start=name,binary=BIN)
            globals()[name.replace('-','_')](Path(td))
            emit(group=name,passed=True,seconds=round(time.monotonic()-t,2))

def production_ui(d):
    assets=seed(d,n=4)
    with UI(d,root(d)) as w:
        w.ready()
        w.size(1420,920)
        w.wait('!!query(".make-home textarea")')
        w.select('.make-home textarea','用最近 3 条本地素材，剪一段 2 秒横屏视频，2 个镜头')
        w.button('设置制作参数')
        w.see('.pd-new')
        assert w.js('return [...document.querySelectorAll(".pd-duo input")].map(v=>v.value)')==['2','2']
        assert w.js('return btn("16:9").getAttribute("aria-pressed")')=='true'
        w.select('.pd-settings input[maxlength="70"]','一日三色')
        w.wait('document.querySelectorAll(".pd-materials>button.chosen").length===3')
        flags="Array.from(document.querySelectorAll('.pd-toggles input'),el=>+el.checked).join('')"
        w.interleave_checks('.pd-toggles label:first-child input','.pd-toggles label:last-child input')
        w.wait(flags+"==='101'",timeout=3)
        w.click('.pd-toggles label:first-child')
        w.click('.pd-toggles label:last-child')
        w.wait(flags+"==='000'",timeout=3)
        w.shot('production-form')
        w.size(900,640)
        w.layout('.pd-new,.pd-new>footer,.pd-form,.pd-picker,.pd-ratios')
        w.shot('form-small')
        w.size(1420,920)
        w.button('开始制作审片')
        w.see('.pd-shot',timeout=45)
        w.wait('query(".pd-screen video")?.readyState>=2',timeout=28)
        key=w.js('return query(".production-rows .current").dataset.production')
        status=lambda:w.api('video.production_status',dict(id=key))
        a=status()
        assert a['state']=='review' and len(a['decisions'])==2
        w.button('跳至第 2 段')
        w.wait('query(".pd-screen video").currentTime>.9')
        w.button('锁定第 1 段')
        w.see('[title="解锁第 1 段"]')
        w.button('备选 1','.pd-shot',1)
        w.shot('production-review')
        w.button('替换','.pd-shot')
        w.button('确认替换')
        w.wait('query(".pd-review header small")?.textContent.includes("v2")')
        w.see('.pd-review footer .primary:not(:disabled)')
        b=status()
        assert b['state']=='review' and b['decisions'][0]['locked'] and b['decisions'][0]['chosen']['asset']==a['decisions'][0]['chosen']['asset']
        assert b['decisions'][1]['chosen']['asset']==a['decisions'][1]['alternatives'][0]['asset']
        assert b['revision']==a['revision']+1
        w.button('添加备选')
        w.see('.pd-supplement')
        w.wait('document.querySelectorAll(".pd-supplement .pd-materials>button").length===1')
        w.button('全选','.pd-supplement')
        w.button('确认添加备选')
        w.has('备选。原审片和锁定状态保持不变')
        updated=status()
        assert updated['preview']==b['preview'] and updated['decisions'][0]['locked']
        assert len(updated['sources'])==4 and updated['revision']==b['revision']
        emit(reviewPool=True,unchangedPreview=True,locked=True)
        w.api('prefs',dict(theme='dark'))
        w.size(900,640)
        w.layout('.pd-review,.pd-review>footer,.pd-review-grid,.pd-inspect,.pd-shot,.pd-publish')
        w.shot('review-small')
        w.button('确认并导出')
        w.button('确认导出')
        w.wait('!!btn("来源表")',timeout=60)
        c=status()
        assert c['state']=='done' and c['output']['media']['audio']
        manifest=json.loads(Path(c['manifestPath']).read_text())
        assert manifest['sha256']==sha(c['outputPath']) and [row['source']['asset'] for row in manifest['clips']]==[dec['chosen']['asset'] for dec in c['decisions']]
        assert [c['output']['media'][k] for k in ('width','height')]==[1920,1080]
        w.size(1420,920)
        w.shot('delivered')
        w.button('打开工程')
        w.see('.studio-frame')
        w.gone('.pd-screen video')
        w.see('.lane-clip')
        w.shot('project-after-approval')
        w.done()
        emit(form=True,review=True,lock=True,replace=True,delivery=True,opened=True)
    with UI(d,root(d)) as w,Model() as m:
        w.ready()
        w.dock('produce')
        w.click('[data-production="'+key+'"]')
        w.wait('!!btn("查看成片")')
        w.button('最小化窗口','.produce-frame')
        w.api('models',m.profile())
        args=dict(name='对话新片',count=2,seconds=2,ratio='16:9',localLimit=3,delivery='review')
        m.call('create_video',**args)
        m.call('create_video',**args)
        body=encode(dict(name='create_video',arguments={**args,'id':key}))
        m.script.append(body)
        w.select('.make-home textarea','用最近 3 条本地素材剪一条 2 秒横屏视频，2 个镜头，先审片。')
        w.button('发给 Agent')
        w.wait('!!btn("确认制作审片")')
        assert len(w.api('video.list_productions'))==1
        w.shot('agent-approval')
        w.wait('query(".agent-frame .tool-message:last-child .tool-title")?.textContent.trim()==="等待你确认"')
        w.button('确认制作审片')
        w.see('.agent-frame .duplicate-creation')
        w.has('已拦截重复请求，保留原制作任务。')
        w.has('本轮制作已提交。这条文字没有再次创建任务。')
        assert '没有执行「创建视频」' not in w.text() and body not in w.text()
        w.gone('.approve-download')
        assert len(w.api('video.list_productions'))==2
        chat=w.api('snapshot')['chat']
        posted=[r['production'] for r in chat['messages'] if r['role']=='tool' and r.get('tool')=='create_video']
        assert len(posted)==1 and posted[0]!=key and chat['messages'][-1]['text']==body
        w.shot('agent-duplicate')
        w.button('查看已提交的制作','.agent-frame .duplicate-creation')
        w.see('.pd-review .pd-shot')
        w.wait('!!btn("确认并导出")')
        new=w.js('return query(".production-rows .current").dataset.production')
        assert key!=new and new==posted[0]
        emit(duplicateBlocked=True,followedOriginal=True,newTasks=1)
        r=w.api('video.production_status',dict(id=new))
        assert r['state']=='review' and r['session'] and not r.get('output') and r['duration']==2000
        assert not m.errors and len(m.records)>=2
        assert len(r['decisions'])==2 and all(d.get('agentSelection') and d['length']>0 for d in r['decisions'])
        w.click('.pd-shot .pd-to-edit')
        w.see('.studio-frame.focused .save-stamp')
        initial=w.value('预览进度')
        w.button('全片总览')
        w.wait('Array.from(query(".overview select")?.options||[]).filter(v=>v.label.startsWith("Agent 选镜")).length===2')
        assert w.value('预览进度')==initial
        w.shot('agent-overview')
        emit(reopened=True,agentApproval=True,priorWrites=0,agentRanges=2,noAutoSeek=True,modelTurns=len(m.records))
        w.done()

def open_edit(w):
    w.ready()
    w.size(1420,920)
    w.dock('studio')
    w.see('.studio-frame .save-stamp')
    w.x.focus()
def saved(w,id,revision=None):
    if revision is None:
        w.wait('query(".save-stamp")?.innerText.includes("已保存")',timeout=12)
    else:
        # A queued keypress can leave the previous saved stamp visible.
        w.wait('query(".save-stamp")?.innerText===arguments[0]',
               '已保存 · v'+str(revision),timeout=12)
    doc=w.api('studio.open',dict(id=id))
    if revision is not None:assert doc['revision']==revision,doc['revision']
    return doc
def key(w,*keys):
    w.js('document.activeElement?.blur()')
    w.x.focus()
    w.x.key(*keys)
    time.sleep(.12)
def voice(w):
    assert os.environ.get('TANG_TEST_PULSE')=='1' and os.environ['PULSE_SERVER'].startswith('unix:/tmp/tang-sound-')
    before=len(w.api('snapshot')['lib']['assets'])
    emit(permissions=w.js("""return [isSecureContext,typeof navigator.mediaDevices,typeof MediaRecorder,
                  typeof MediaRecorder==='function'&& MediaRecorder.isTypeSupported('audio/webm;codecs=opus')]"""))
    w.button('录制旁白')
    w.see('[aria-label=跟画面录音]')
    assert not w.js('return query("[aria-label=跟画面录音]").checked')
    w.button('开始录音')
    w.wait('!!(btn("完成并插入")||query(".negative.selectable"))',timeout=9)
    assert not w.js('return query(".negative.selectable")?.innerText ?? ""'),w.text()[-900:]
    time.sleep(1.3)
    w.shot('voice')
    w.button('完成并插入')
    w.wait('!!query(".lane-clip.audio") && !query(".voice-monitor")')
    assets=w.api('snapshot')['lib']['assets']
    assert len(assets)==before+1 and any(a['topic']=='录音' and a['duration']>200 for a in assets)
    emit(microphone=True,assets=len(assets))
def mic(d):
    seed(d,1,True)
    with UI(d,root(d)) as w:
        open_edit(w)
        voice(w)
        w.done()

def upgrade_ui(d):
    from upgrade import legacy_fixture,inventory_of
    source=d/'Videos'/'棠剪'
    legacy_fixture(source,2)
    before=inventory_of(source)
    dest=d/'copies'
    dest.mkdir()
    prefs=d/'config/tang-video/native-preferences.json'
    prefs.parent.mkdir(parents=True)
    original=encode(dict(workspace=source,theme='light',confirmAI=False,category='我的片段',sub='',shortcuts=True))
    prefs.write_text(original)
    with UI(d) as w:
        w.has('发现旧版工作区')
        assert w.api('snapshot')['legacyFormat']==2
        assert '格式 2' in w.text() and '重新连接' not in w.text()
        w.layout('.welcome,.welcome button')
        w.shot('legacy-workspace')
        w.button('导入旧版副本','.welcome')
        w.has(str(source))
        w.see('.modal input[type=checkbox]')
        assert not w.js('return query(".modal input").checked')
        w.button('取消','.modal')
        w.gone('.modal')
        assert prefs.read_text()==original and inventory_of(source)==before and not list(dest.iterdir())
        w.button('导入旧版副本','.welcome')
        w.button('选择保存位置','.modal')
        w.x.path('选择新副本的上级目录',dest)
        w.has('已打开新版副本')
        w.button('知道了','.modal')
        ready=w.ready()
        assert not ready.get('problem') and not ready.get('legacyFormat')
        lib=ready['lib']
        new=Path(lib['workspace'])
        assert new.parent==dest and len(lib['assets'])==1 and inventory_of(source)==before
        assert json.loads((new/'.tang-workspace/upgrade-report.json').read_text())['from']==2
        assert json.loads(prefs.read_text())['workspaceId']==lib['id']
        assert '旧工作区已变更' in w.deny('workspace',dict(op='upgrade',fromSaved=True))
        w.done()
    # A normal launch must use the new workspace, without a path argument.
    other=d/'v3'
    legacy_fixture(other)
    other_before=inventory_of(other)
    with UI(d) as w:
        assert w.ready()['lib']['id']==lib['id'] and '发现旧版工作区' not in w.text()
        w.dock('settings')
        w.button('工作区与备份','.settings-frame')
        w.button('导入旧版副本','.settings-frame')
        w.button('选择旧工作区','.modal')
        w.x.path('选择已关闭的旧工作区',other)
        w.x.path('选择新副本的上级目录',dest)
        w.has('已打开新版副本')
        w.button('知道了','.modal')
        live=w.ready()['lib']
        report=Path(live['workspace'])/'.tang-workspace/upgrade-report.json'
        assert json.loads(report.read_text())['from']==3 and live['id']!=lib['id']
        assert inventory_of(source)==before and inventory_of(other)==other_before
        w.done()
    emit(legacyStartup=2,cancelPreserved=True,normalRestart=True,manualImport=3,sourcesUnchanged=True)

def reconnect(d):
    with Service(d,name='other') as other:oid=other.info['workspace']
    seed(d,0)
    folder=root(d)
    off=d/'unplugged'
    with UI(d,folder) as w:
        open_edit(w)
        first=w.api('snapshot')['lib']['id']
        id=w.api('studio.list')[0]['id']
        file=Path('projects')/id/'project.json'
        def read(base):return json.loads((base/file).read_text())['items'][0]['text']
        key(w,'Control_L','t')
        w.label('字幕内容','已经落盘')
        saved(w,id)
        w.button('保存历史版本 Ctrl+S')
        saved(w,id)
        assert read(folder)=='已经落盘'
        folder.rename(off)
        last='断开期间的最后一次修改'
        w.label('字幕内容',last)
        try:w.api('jobs.cancel',dict(id=uid()))
        except RuntimeError:pass
        w.see('.reconnect-top',timeout=6)
        assert w.value('字幕内容')==last and read(off)=='已经落盘'
        assert not folder.exists()
        (d/'other').rename(folder)
        w.click('.reconnect-top')
        w.wait('!!query(".toast")',timeout=8)
        w.shot('reconnect')
        assert not w.api('snapshot').get('lib') and w.value('字幕内容')==last and not (folder/file).exists()
        assert read(off)=='已经落盘'
        folder.rename(d/'other')
        off.rename(folder)
        w.click('.reconnect-top')
        w.gone('.reconnect-top')
        saved(w,id)
        assert read(folder)==last and w.api('snapshot')['lib']['id']==first!=oid
        w.button('撤销 Ctrl+Z')
        saved(w,id)
        assert read(folder)=='已经落盘'
        w.done()
        emit(removal=True,rejectedReplacement=True,retainedText=True,undo=True)

def exercise(d,n=1,*,asr=False):
    from offline import speech
    with Service(d) as s:
        if asr:enable_models(s,'sensevoice-int8')
        assets=load(s,[speech(d),ROOT/'.build/intelligence/zh.wav'])
        f=film('录音与剪辑',640,360)
        if n:item(f,assets[0],length=6000)
        return assets,s('studio.create',dict(film=f))
def fill(w,k,v,scope=''):
    w.select(scope+' [aria-label="'+k+'"]',v)
    w.js('document.activeElement.blur()')
def tick(w,txt):
    w.js("""const el=[...document.querySelectorAll("label")].find(l=>l.innerText.trim()===arguments[0]&&l.querySelector("input[type=checkbox]"))
              if(!el)throw Error(arguments[0]);if(!el.querySelector('input').checked)el.click()""",txt)
def add(w,title):
    w.js("""let b=document.querySelector(".bin-card button[aria-label='添加 "+arguments[0]+"']")
                if(!b)throw Error("missing card "+arguments[0]);b.click()""",title)
def studio(d):
    assets,f=exercise(d)
    id=f['id']
    with UI(d,root(d)) as w:
        open_edit(w)
        sc='.studio-frame'
        btn=lambda name:w.button(name,sc)
        seek=lambda t:w.label('预览进度',t)
        w.see('.lane-clip.video')
        w.wait('query(".viewbox canvas")?.dataset.frame==="0"',timeout=9)
        visible_color(w,'.viewbox canvas',0)
        btn('播放 空格')
        w.wait('+query(".monitor-range").value>400',timeout=7)
        btn('暂停 空格')
        w.drag('.lane-clip.video',0,0,xf=.27)
        seek(2200)
        key(w,'Control_L','b')
        assert len(saved(w,id)['items'])==2
        key(w,'Control_L','z')
        assert len(saved(w,id)['items'])==1
        key(w,'Control_L','Shift_L','z')
        btn('转场')
        fill(w,'入场','dissolve')
        btn('基础')
        btn('添加关键帧')
        seek(4500)
        fill(w,'缩放',125)
        seek(400)
        key(w,'Control_L','t')
        fill(w,'字幕内容','暮 色 山 湖')
        fill(w,'字号',7)
        btn('素材')
        add(w,assets[1]['title'])
        w.see('.lane-clip.audio')
        tick(w,'其他轨道发声时自动压低')
        seek(1350)
        w.drag('.lane-clip.video',0,0,xf=.27)
        w.see('.lane-clip.video.selected')
        w.shot('studio')
        w.size(860,620)
        w.layout('.studio-frame,.viewbox')
        w.shot('studio-small')
        w.size(1420,920)
        items=saved(w,id)['items']
        assert len(items)==4 and any(i['intro']=='dissolve' and len(i['keys'])==2 for i in items),items
        assert any(i['kind']=='audio' and i['duck'] for i in items)
        assert any(i['kind']=='text' and i['text']=='暮 色 山 湖' for i in items)
        emit(split=True,undo=True,redo=True,keyframes=2,duck=True,title=True)
        btn('音频')
        btn('分离原声至音频轨')
        w.wait('document.querySelectorAll(".lane-clip.audio").length===2')
        key(w,'Control_L','z')
        w.wait('document.querySelectorAll(".lane-clip.audio").length===1')
        voice(w)
        w.wait('document.querySelectorAll(".lane-clip.audio").length===2')
        key(w,'Control_L','s')
        exported=saved(w,id)
        seek(80)
        btn('合成预览')
        w.wait('!!btn("返回时间线") && query(".viewbox video")?.readyState>=2',timeout=28)
        w.wait('query(".viewbox video")?.currentTime>.15',timeout=6)
        w.shot('studio-rendered')
        btn('返回时间线')
        w.gone('.viewbox video')
        btn('导出')
        for k,v in [('宽',480),('高',270),('编码设备','cpu')]:fill(w,k,v,'.output-panel')
        assert not w.js('return query("[aria-label=复用成片画面]").checked')
        w.click('.output-panel [aria-label=复用成片画面]')
        w.shot('export-panel')
        w.button('加入导出队列','.output-panel')
        w.see('.tasks-frame')
        r=until(lambda:next((j for j in w.api('snapshot')['lib']['jobs'] if j['kind']=='render'),{}))
        r=job(w,r['id'])
        assert r['state']=='done',r
        streams=frames(r['path'])
        assert len(streams)==2 and streams[0]['width']==480 and streams[0]['height']==270
        assert r['stats']['verifiedReuse'] and not r['stats']['videoHit'],r
        emit(render=streams,reuseOptIn=True)
        w.dismiss('tasks')
        w.dismiss('studio')
        w.dock('projects')
        w.see('.fm-card')
        w.button('打开工程','.projects-frame')
        w.see('.lane-clip')
        assert saved(w,id)['items']==exported['items']
        w.done()

def visible_color(w,selector,channel):
    from visible import Screen
    xy=w.js("""const r=query(arguments[0]).getBoundingClientRect();return [Math.round(r.x+r.width*.39),Math.round(r.y+r.height*.4)]""",selector)
    s=Screen()
    def rgb():
        im=s.x.XGetImage(s.d,s.root,*xy,1,1,0xffffffff,2)
        assert im
        try:v=s.x.XGetPixel(im,0,0)
        finally:s.x.XDestroyImage(im)
        return [v>>16&255,v>>8&255,v&255]
    try:emit(visibleColor=until(rgb,lambda a:a[channel]>190 and max(a[:channel]+a[channel+1:])<40,timeout=4))
    finally:s.close()

def gestures(d):
    assets,f=exercise(d,0,asr=True)
    id=f['id']
    with UI(d,root(d)) as w:
        open_edit(w)
        clip='.lane-clip.video'
        sc='.studio-frame'
        modal='.desktop>.shade'
        btn=lambda name:w.button(name,sc)
        track='.rail-row.video'
        blank=track+' .track-body'
        card='[data-bin="'+assets[0]['id']+'"]'
        w.see(card)
        dx,dy=w.js("""const a=query(arguments[0]).getBoundingClientRect(),b=query(arguments[1]).getBoundingClientRect()
          return [b.x+76-a.x-a.width*.32,b.y+24-a.y-a.height*.8]""",card,blank)
        w.drag(card,dx,dy,xf=.32,yf=.8)
        w.see(clip,timeout=5)
        initial=saved(w,id)['items'][0]
        assert initial['start']==1000,initial['start']
        w.drag(clip+' .clip-edge.r',-76,0)
        assert saved(w,id)['items'][0]['length']==5000
        w.drag(clip+' .clip-edge.l',76,0)
        i=saved(w,id)['items'][0]
        assert [i['offset'],i['start'],i['length']]==[1000,2000,4000],i
        dy=w.js('return query(arguments[0],1).getBoundingClientRect().y-query(arguments[0]).getBoundingClientRect().y',track)
        w.drag(clip,76,dy)
        i=saved(w,id)['items'][0]
        assert i['track']==f['tracks'][1]['id']
        btn('消除当前轨道间隙')
        assert saved(w,id)['items'][0]['start']==0
        lane=track+'[data-track="'+i['track']+'"]'
        w.button('锁定轨道',lane)
        key(w,'Delete')
        assert len(saved(w,id)['items'])==1
        w.button('解锁轨道',lane)
        w.button('隐藏轨道',lane)
        w.button('轨道静音',lane)
        l=saved(w,id)['tracks'][1]
        assert l['hidden'] and l['muted']
        w.button('显示轨道',lane)
        w.button('恢复轨道声音',lane)
        key(w,'Control_L','c')
        key(w,'End')
        key(w,'Control_L','v')
        assert [i['start'] for i in saved(w,id)['items']]==[0,4000]
        btn('转场')
        fill(w,'入场','dissolve')
        btn('创建动态交叠')
        w.button('创建交叠',modal)
        overlay=saved(w,id)
        assert len(overlay['items'])==3 and len([t for t in overlay['tracks'] if t.get('transitionFor')])==1
        w.shot('dynamic')
        key(w,'Control_L','z')
        assert len(saved(w,id)['items'])==2
        def toggle():
            x=w.x
            shift=x.x.XKeysymToKeycode(x.d,x.x.XStringToKeysym(b'Shift_L'))
            x.t.XTestFakeKeyEvent(x.d,shift,1,1)
            try:w.drag(clip,0,0)
            finally:x.t.XTestFakeKeyEvent(x.d,shift,0,1);x.sync()
        toggle()
        assert w.js('return document.querySelectorAll(".lane-clip.selected").length')==2
        toggle()
        key(w,'Shift_L','Delete')
        assert len(saved(w,id)['items'])==1
        key(w,'Home')
        key(w,'m')
        w.select(modal+' input','开场')
        w.button('添加',modal)
        assert saved(w,id)['markers']==[dict(at=0,name='开场')]
        emit(drag=True,trim=True,move=True,lock=True,hidden=True,mute=True,paste=True,transition=True,multi=True,ripple=True,marker=True)
        subs=d/'edit.srt'
        subs.write_text('1\r\n00:00:00,500 --> 00:00:01,500\r\n清晨甲\r\n\r\n2\r\n00:00:02,000 --> 00:00:03,000\r\n清晨乙\r\n')
        btn('字幕')
        btn('导入')
        w.x.path('导入字幕',subs)
        w.see('.cue-list button')
        w.label('查找字幕','清晨')
        w.label('替换为','傍晚')
        btn('替换全部')
        w.label('字幕格式','vtt')
        btn('导出字幕')
        out=d/'edit.vtt'
        w.x.path('导出字幕',out,True)
        until(out.is_file)
        assert all(i in out.read_text() for i in ('WEBVTT','傍晚甲','傍晚乙'))
        w.click('.cue-list button')
        btn('连同画面剪掉')
        w.button('删除并合拢',modal)
        def end():return max(i['start']+i['length'] for i in saved(w,id)['items'])
        assert end()==3000
        key(w,'Control_L','z')
        assert end()==4000
        w.drag(clip,0,0)
        btn('识别')
        btn('识别当前片段')
        def has_words():
            return any(any(k in v.get('text','') for k in ('早上','时间','下午','开放','点')) for v in w.api('studio.open',dict(id=id))['items'])
        until(has_words,timeout=40)
        assert w.api('studio.cards')[0]['clips']>=2
        emit(subs=True,batchReplace=True,ASR=True)
        conflicts(w,id)

def conflicts(w,id):
    sc='.studio-frame'
    modal='.desktop>.shade'
    btn=lambda k:w.button(k,sc)
    original=saved(w,id)
    w.api('studio.save',dict(film={**original,'name':'外部修改保留'}))
    key(w,'Control_L','t')
    w.wait('query(".save-stamp")?.innerText.includes("保存失败")')
    btn('关闭窗口')
    w.button('取消',modal)
    assert w.api('studio.open',dict(id=id))['name']=='外部修改保留'
    btn('另存工程副本')
    w.select(modal+' input','冲突恢复验证')
    w.button('另存',modal)
    w.wait('query(".film-name")?.innerText.includes("冲突恢复验证")')
    copied=next(v['id'] for v in w.api('studio.list') if v['name']=='冲突恢复验证')
    assert copied!=id and len(saved(w,copied)['items'])==len(original['items'])+1
    assert os.environ.get('TANG_TEST_PULSE')=='1' and os.environ['PULSE_SERVER'].startswith('unix:/tmp/tang-sound-')
    btn('录制旁白')
    btn('开始录音')
    w.wait('!!btn("完成并插入")')
    w.api('window',dict(action='close'))
    w.has('请先停止录音并保存工程')
    w.wait('!document.body.inert')
    btn('取消')
    w.gone('.voice-monitor')
    key(w,'Control_L','t')
    w.label('字幕内容','快速退出测试')
    w.clean()
    w.label('字幕内容','最后一次编辑已保存')
    w.x.key('Control_L','q')
    until(lambda:not w.x.windows().values() or '棠剪 · 视频工作台' not in w.x.windows().values(),timeout=8)
    latest=json.loads((root(w.folder)/'projects'/copied/'project.json').read_text())
    assert any(i['text']=='最后一次编辑已保存' for i in latest['items'])
    emit(conflict=True,saveAs=True,retainedRecording=True,flushed=True)

def send(w,message):
    w.select('.agent-frame textarea',message)
    w.x.focus()
    w.x.key('Return')
def panels(d):
    seed(d,1)
    with UI(d,root(d)) as w,Model() as m,Model(True) as alt:
        w.ready()
        w.size(1420,920)
        w.dock('download')
        w.select('.download-frame textarea','BV114h96GEyq:2\nhttps://www.bilibili.com/video/BV114h96GEyq\n无效输入')
        w.button('检查链接','.download-frame')
        w.see('.parsed')
        w.shot('checked-links')
        w.dock('agent')
        w.button('配置模型','.agent-frame')
        w.see('.provider-form')
        sc='.settings-frame'
        btn=lambda name:w.button(name,sc)
        toggle='每次由 Agent 提交下载前都请我确认'
        tick(w,toggle)
        until(lambda:w.api('snapshot')['prefs'].get('confirmAI')==True,timeout=5)
        w.js('const l=[...document.querySelectorAll("label")].find(v=>v.innerText.includes(arguments[0]));l.querySelector("input").click()',toggle)
        until(lambda:w.api('snapshot')['prefs'].get('confirmAI')==False,timeout=5)
        btn('运行环境')
        w.see('.health-row')
        btn('平台接入')
        btn('初始化 B 站')
        w.wait('!!btn("停用 B 站")',timeout=35)
        w.shot('platform')
        btn('工作区与备份')
        w.shot('storage')
        def configure(srv,label):
            btn('模型服务')
            before=w.api('snapshot')['models']
            btn('新增服务商')
            w.wait('document.querySelectorAll(".provider-option").length===14')
            w.wait('[...document.querySelectorAll(".provider-option img")].every(i=>i.naturalWidth>0)')
            if not srv.anthropic:
                w.shot('provider-presets')
                w.label('搜索服务商','kimi coding')
                btn('Kimi Coding Plan')
                w.has('https://api.kimi.com/coding/v1')
                w.label('服务密钥','discard-me')
                btn('高级设置')
                w.select(sc+' [placeholder="https://…/v1"]',srv.profile()['baseUrl'])
                assert w.value('服务密钥')==''
                w.label('服务密钥','discard-me')
                btn('更换服务商')
            btn('Anthropic 兼容接口' if srv.anthropic else 'OpenAI 兼容接口')
            assert w.value('服务密钥')=='' and w.value('协议')==srv.profile()['api']
            w.select(sc+' [placeholder="服务商名称"]',label)
            w.select(sc+' [placeholder="https://…/v1"]',srv.profile()['baseUrl'])
            if srv.anthropic:
                keyfile=d/'key'
                keyfile.write_text(srv.key)
                btn('从文件导入')
                w.x.path('选择仅含服务商密钥',keyfile)
                w.see('[placeholder="已导入文件密钥"]')
            else:
                w.label('服务密钥',srv.key)
            srv.metadata={'demo-a':dict(context_length=131072,max_output_tokens=32768,
                think_efforts={'valid_efforts':['low','high','max'],'default_effort':'high'}),
                'demo-b':dict(limit={'context':32768,'output':4096},supports_reasoning=False)}
            btn('获取模型列表')
            w.button('信任并继续')
            w.has('在线模型 2')
            w.label('搜索模型','demo-a')
            tick(w,'demo-a')
            btn('清空搜索')
            tick(w,'demo-b')
            btn('设为默认模型 demo-b')
            w.has('上下文 32,768')
            btn('模型参数')
            assert w.js('return query(`[aria-label="思考强度"]`).disabled')
            w.label('配置模型参数','demo-a')
            w.has('服务商接口 131,072')
            assert w.js('return query(`[aria-label="思考强度"]`).options.length')==4
            w.label('最大输出','2048')
            w.label('思考强度','low')
            btn('恢复自动')
            assert w.value('最大输出')=='' and w.value('思考强度')==''
            w.label('最大输出','2048')
            w.label('思考强度','low')
            btn('刷新列表')
            until(lambda:srv.list_requests>=2)
            btn('设为默认模型 demo-a')
            w.has('输出 2,048')
            btn('测试连接')
            w.has('连接成功')
            assert w.api('snapshot')['models']==before
            btn('保存并启用')
            w.wait('!!btn("新增服务商")')
            a=w.api('snapshot')
            p=next(p for p in a['models']['profiles'] if p['label']==label)
            assert p['temporary'] and p['hasKey'] and srv.key not in encode(a)
            assert p['selected']=='demo-a' and p['models']==['demo-a','demo-b']
            assert p['parameters']['demo-a']['manual']==dict(output=2048,effort='low')
            assert p['parameters']['demo-b']['output']==4096
            btn('模型参数')
            w.see('[aria-label="思考强度"]')
            assert w.value('思考强度')=='low' and w.value('最大输出')=='2048'
            w.js('query(".model-options").scrollIntoView({block:"center"})')
            w.shot('provider-parameters')
            btn('模型参数')
            srv.catalog=['demo-a','demo-c','model-1','model-2','model-3','model-4']
            btn('获取模型列表')
            w.has('待确认')
            btn('只看已选')
            w.wait('document.querySelectorAll(".provider-model").length===2')
            w.shot('provider-online-'+('anthropic' if srv.anthropic else 'openai'))
            btn('查看全部')
            btn('手动添加模型')
            w.label('可用模型 ID','manual-model')
            btn('添加')
            w.has('已选 3/50')
            btn('新增服务商')
            btn('取消')
            assert w.api('snapshot')['models']==a['models']
            w.shot('service-'+('anthropic' if srv.anthropic else 'openai'))
            w.dismiss('settings')
            return p['id']
        id=configure(m,'本地模拟')
        m.script.append('收到。demo-a')
        send(w,'合成消息测试')
        w.has('收到。demo-a')
        assert m.records[-1]['max_tokens']==2048 and m.records[-1]['reasoning_effort']=='low'
        w.label('选择对话模型',id+'#demo-b')
        until(lambda:next(p for p in w.api('snapshot')['models']['profiles'] if p['id']==id)['selected']=='demo-b')
        m.call('library_search',keyword='film')
        m.script.append('已完成本地检索。')
        send(w,'查找本地素材库的 film')
        w.has('已完成本地检索。')
        assert m.records[-1]['model']=='demo-b' and len(m.records)>=4
        assert m.records[-1]['max_tokens']==4096 and 'reasoning_effort' not in m.records[-1]
        assert '本地素材' in w.text()
        w.shot('chat-live')
        resume=threading.Event()
        def slow(http,body):
            resume.wait(6)
            return '过期答复'
        m.script.append(slow)
        send(w,'慢回复')
        until(lambda:len(m.records)>=5,timeout=8)
        w.button('停止回复','.agent-frame')
        try:w.has('已停止回复',timeout=5)
        finally:resume.set()
        w.size(940,643)
        w.shot('chat-small')
        w.dock('settings')
        btn('运行环境')
        w.shot('runtime-small')
        w.size(1420,920)
        id2=configure(alt,'第二渠道')
        assert id!=id2
        alt.script.append('另一种协议的回复。')
        send(w,'测试切换')
        w.has('另一种协议的回复。')
        assert alt.records[-1]['output_config']=={'effort':'low'} and alt.records[-1]['max_tokens']==2048
        assert '过期答复' not in w.text()
        until(lambda:not w.api('snapshot')['chat']['busy'])
        prior=w.api('snapshot')['chat']['messages']
        body=encode(dict(name='production_status',arguments=dict(id='unverified-id')))
        alt.script.append(body)
        send(w,'看一下制作进度')
        panel='.agent-frame .text-tool-notice'
        w.see(panel)
        w.has('没有执行「查询制作进度」')
        assert body not in w.text()
        w.click(panel+' summary')
        w.has(body)
        w.click(panel+' summary')
        w.gone(panel+' details[open]')
        after=w.api('snapshot')['chat']
        extra=after['messages'][len(prior):]
        assert not after['busy'] and not after.get('approval')
        assert [row['role'] for row in extra]==['user','assistant'] and extra[-1]['text']==body
        assert not w.api('video.list_productions')
        emit(textToolCollapsed=True,verbatim=True,toolsFromText=0)
        w.dock('settings')
        btn('模型服务')
        count=len(w.api('snapshot')['models']['profiles'])
        btn('新增服务商')
        btn('Kimi Coding Plan')
        w.label('服务密钥','fixture-no-network')
        tick(w,'k3.2-flash')
        btn('保存并启用')
        w.wait('!!btn("新增服务商")')
        state=w.api('snapshot')['models']
        assert state['active']=='kimi-coding' and len(state['profiles'])==count
        btn('新增服务商')
        btn('Kimi Coding Plan')
        w.has('Kimi Coding Plan (2)')
        btn('取消')
        w.size(940,643)
        w.layout('.settings-page')
        w.shot('provider-small')
        w.done()
        emit(links=True,protocols=2,openai=len(m.records),anthropic=len(alt.records),tool=True,stopped=True)

def desktop(d):
    seed(d,0)
    src=fixture(d,2,640,360,11).rename(d/'sample.mp4')
    original=sha(src)
    modal='.desktop>.shade'
    with UI(d,root(d)) as w:
        w.ready()
        w.size(1420,920)
        w.api('pi.start')
        w.dock('library')
        w.click('.side-section button')
        w.select(modal+' input','项目一')
        w.button('新建',modal)
        w.see('.project-item.current')
        project=w.api('snapshot')['lib']['projects'][0]['id']
        w.button('导入素材','.library-frame')
        w.x.path('选择本地素材',src)
        w.open_asset()
        w.wait('query(".detail-media .source-frame img")?.naturalWidth>0')
        w.button('播放原片')
        w.wait('query(".detail-media video")?.currentTime>.08')
        w.button('暂停原片')
        w.button('收藏','.library-frame')
        until(lambda:w.api('snapshot')['lib']['assets'][0].get('favorite'))
        w.button('去剪辑','.library-frame')
        w.see('.cutter .waveform')
        w.wait('query(".cutter video")?.readyState>=2')
        w.shot('editor')
        rate='.cutter [aria-label="播放速度"]'
        w.select(rate,1.5)
        w.button('播放（空格）','.cutter')
        w.wait('query(".cutter video").playbackRate===1.5 && query(".cutter video").currentTime>.25',timeout=10)
        w.button('暂停（空格）','.cutter')
        w.wait('query(".cutter video").paused')
        paused=w.js('return query(".cutter video").currentTime')
        w.select(rate,.75)
        w.button('播放（空格）','.cutter')
        w.wait('query(".cutter video").playbackRate===.75 && query(".cutter video").currentTime>arguments[0]+.35',paused,timeout=10)
        w.select(rate,1)
        w.wait('query(".cutter video").playbackRate===1 && query(".cutter video").currentTime>arguments[0]+.7',paused,timeout=10)
        w.button('暂停（空格）','.cutter')
        w.wait('query(".cutter video").paused')
        emit(editorRates=[1.5,.75,1],resumed=True)
        w.drag('.ruler',0,0,xf=.16)
        key(w,'i')
        key(w,'Right')
        assert w.value('入点')!='00:00:00.000'
        old=w.value('出点')
        w.drag('[data-grip="end"]',65,0)
        assert w.value('出点')!=old
        fill(w,'出点','8')
        fill(w,'入点','00:00:03.000')
        assert w.value('出点')=='00:00:08.000' and w.value('入点')=='00:00:03.000'
        w.label('入点','4')
        w.x.key('Escape')
        w.wait('!document.activeElement.matches("input")')
        assert w.value('入点')=='00:00:03.000'
        key(w,'p')
        w.wait('query(".cutter video").currentTime>3.04',timeout=6)
        key(w,'space')
        w.button('框选区域')
        w.see('.cleanup-overlay')
        dx,dy=w.js('const r=query(".cleanup-overlay").getBoundingClientRect();return [r.width*.22,r.height*.125]')
        w.drag('.cleanup-overlay',dx,dy,xf=.68,yf=.055)
        w.see('.cleanup-rect')
        fill(w,'片段名称','镜头 01')
        fill(w,'一级分类','空镜')
        fill(w,'二级分类','夜景')
        w.shot('selection')
        w.button('生成三版对比')
        w.see('.compare-dialog',timeout=35)
        w.wait('document.querySelectorAll(".compare-grid video").length===3&&[...document.querySelectorAll(".compare-grid video")].every(v=>v.readyState>=2)')
        w.button('同步播放')
        w.wait('query(".compare-dialog video").currentTime>.17')
        w.button('暂停对比')
        ts=w.js('return [...document.querySelectorAll(".compare-grid video")].map(v=>v.currentTime)')
        assert max(ts)-min(ts)<.4,ts
        key(w,'space')
        w.wait('!!btn("暂停对比")')
        key(w,'Control_L','j')
        w.see('.tasks-frame.focused')
        w.wait('!!btn("同步播放")&&[...document.querySelectorAll(".compare-grid video")].every(v=>v.paused)')
        w.js("""
          window.backgroundKeys=[]
          window.backgroundPlays=0
          for(const v of document.querySelectorAll('.compare-grid video'))
            v.addEventListener('play',()=>window.backgroundPlays++)
          window.addEventListener('keydown',e=>{
            if((e.key===' '||e.key==='Escape')&&query('.tasks-frame.focused'))
              setTimeout(()=>backgroundKeys.push([e.key,e.defaultPrevented]),0)
          },true)
        """)
        key(w,'space')
        key(w,'Escape')
        w.wait('backgroundKeys.length===2')
        assert w.js('return [backgroundKeys,backgroundPlays]')==[[[' ',False],['Escape',False]],0]
        w.dismiss('tasks')
        w.see('.editor-frame.focused .compare-dialog')
        w.js('btn("局部修复",".compare-grid").focus()')
        w.x.key('space')
        w.wait('!!btn("采用局部修复")')
        assert w.js('return !!btn("同步播放")&&backgroundPlays===0')
        emit(case='comparison-shortcuts',pausedOnBlur=True,backgroundPlays=0,retained=True,selectedBySpace=True)
        w.shot('compare')
        w.button('采用局部修复')
        w.dismiss('editor')
        key(w,'Control_L','j')
        w.button('查看对比','.tasks-frame')
        w.see('.compare-dialog')
        w.button('局部修复','.compare-grid')
        w.button('采用局部修复')
        w.gone('.compare-dialog')
        assert w.value('片段名称')=='镜头 01' and w.value('入点')=='00:00:03.000' and w.value('一级分类')=='空镜'
        key(w,'Control_L','s')
        a=until(lambda:next((a for a in w.api('snapshot')['lib']['assets'] if a['kind']=='clip'),None),timeout=30)
        assert a['title']=='镜头 01' and a['topic']=='空镜' and a['sub']=='夜景'
        assert a['clip']['mode']=='repair' and a['clip']['start']==3000 and a['clip']['end']==8000
        assert a['clip']['sourceHash']==original and len(a['clip']['boxes'])==1 and abs(a['duration']-5000)<65
        id=a['id']
        w.size(952,662)
        w.shot('edit-small')
        assert len(w.api('snapshot')['lib']['projects'][0]['assets'])==2
        w.done()
        emit(project=True,compare=ts,reopenComparison=True,repaired=True)
    with UI(d,root(d)) as w:
        w.ready()
        w.dock('library')
        w.open_asset('.open-asset[title="镜头 01"]')
        w.button('重剪','.library-frame')
        w.see('.cleanup-rect')
        assert w.value('入点')=='00:00:03.000' and w.value('出点')=='00:00:08.000'
        fill(w,'片段名称','镜头 02')
        w.button('裁剪画面','.edit-block')
        w.click('.save-panel .primary')
        w.dismiss('editor')
        lib=until(lambda:w.api('snapshot')['lib'],lambda v:v['totals']['clip']==2,timeout=30)
        assert lib['assets'][0]['height']<360 and lib['assets'][0]['clip']['mode']=='crop'
        assert sha(src)==original
        w.button('返回素材库')
        emit(recut=True,backgroundExport=True,originalUnchanged=True)
        backup_ui(w,d,lib,project,id)
        w.done()

def backup_ui(w,d,lib,project,id):
    sc='.settings-frame'
    btn=lambda name:w.button(name,sc)
    w.dock('settings')
    btn('工作区与备份')
    btn('统计工作区占用')
    w.has('索引及快照')
    old=d/'legacy-warning'
    (old/'bilibili-materials').mkdir(parents=True)
    # Model the old two-library layout. GTK autocompletes a lone subfolder.
    (old/'materials').mkdir()
    (old/'bilibili-materials/索引.jsonl').write_text('{"page":0}\n')
    btn('选择旧库目录')
    w.x.path('选择旧版工作区的上级目录',old)
    w.wait('Array.from(document.querySelectorAll(".settings-frame .selectable")).some(e=>e.textContent===arguments[0])',str(old))
    w.has('索引.jsonl 第 1 行')
    w.has('此目录中未发现可迁移的旧库记录。')
    btn('取消')
    dest=d/'saved'
    dest.mkdir()
    btn('创建备份')
    w.x.path('保存工作区副本',dest)
    w.see('.tasks-frame')
    copy=until(lambda:next((j for j in w.api('snapshot')['lib']['jobs'] if j['kind']=='backup' and j['state']=='done'),None),timeout=15)
    w.dismiss('tasks')
    # Also verify portability by renaming the copy before opening.
    out=Path(copy['path']).rename(dest/'copy')
    btn('打开备份')
    w.button('继续','.desktop>.shade')
    w.x.path('打开包含 .tang-workspace 的备份目录',out)
    live=until(lambda:w.api('snapshot').get('lib'),lambda l:l and l['workspace']==str(out),timeout=15)
    assert live['id']!=lib['id'] and live['projects'][0]['id']==project and len(live['assets'])==3
    assert next(a for a in live['assets'] if a['id']==id)['clip']['start']==3000
    assert not live['jobs'] and all(sha(out/a['file'])==a['sha'] for a in live['assets'])
    w.api('asset',dict(op='trash',id=id))
    trash=out/'.tang-workspace'/'trash'/(id+'.mp4')
    moved=trash.rename(d/'moved.mp4')
    w.api('scan')
    until(lambda:next(a for a in w.api('snapshot')['lib']['assets'] if a['id']==id).get('missing'),timeout=15)
    w.dock('library')
    w.click('.library-side .lib-link.missing')
    w.see('.library-side .lib-link.missing.current')
    w.open_asset('.open-asset[title="镜头 01"]')
    w.has('回收站中的文件已失效')
    w.button('重新定位')
    w.x.path('选择与失效素材相同的文件',moved)
    w.wait('!!btn("恢复素材")')
    assert sha(trash)==sha(moved)
    w.button('永久删除')
    w.button('取消','.desktop>.shade')
    assert trash.exists()
    w.button('恢复素材')
    until(lambda:any(a['id']==id and not a.get('missing') and not a.get('trashed') for a in w.api('snapshot')['lib']['assets']))
    emit(backup=True,relocation=True,trashRestore=True,assets=3)

def background(d):
    # Every required source contains two distinct scenes. Changing the last
    # shot must retain all ten sources and the other nine editorial decisions.
    files=[]
    for n,color in enumerate(['ff3131','3155ff','3add4e','f9d23d','884ca3','49cbde','fd8f43','254750','cfd6e8','af395b']):
        path=d/f'scenes-{n}.mp4'
        ff('-f','lavfi','-i',f'color=c=0x{color}:s=360x640:r=25','-f','lavfi','-i','testsrc2=size=240x160:rate=25',
            '-f','lavfi','-i',f'sine=frequency={220+30*n}:sample_rate=48000','-filter_complex',
            "[0:v][1:v]overlay=60:235,negate=enable='gte(t,4)'",
            '-t','8','-threads','2','-c:v','libx264','-preset','veryfast','-pix_fmt','yuv420p','-c:a','aac',path)
        files.append(path)
    with Service(d) as s:ids=[a['id'] for a in load(s,files)]
    opts=dict(name='十条必用',ids=ids,count=10,mustUseAll=True,ratio='9:16',seconds=30,delivery='review',threshold=10)
    env=dict(TANG_IDLE_SECONDS='20')
    with UI(d,root(d),environment=env) as w:
        w.ready()
        pid=w.api('video.info')['pid']
        result=w.api('video.create_video',opts)
        assert result['state'] in ('queued','running')
        k=result['id']
        w.done()
    assert Path('/proc',str(pid),'exe').exists()
    assert cli(w,'info')['pid']==pid
    with UI(d,root(d),environment=env) as w:
        w.ready()
        assert w.api('video.info')['pid']==pid
        def wait(state):
            v=until(lambda:w.api('video.production_status',dict(id=k)),lambda v:v['state'] not in ('running','queued','pausing'),timeout=100)
            assert v['state']==state,(v['state'],v.get('error'))
            return v
        first=wait('review')
        assert first['duration']==30000 and set(first['spec']['requiredIds'])==set(ids)
        head,tail=first['decisions'][0],first['decisions'][-1]
        original=w.api('studio.open',dict(id=first['film']))
        asset=tail['chosen']['asset']
        rows=w.api('studio.insight',dict(id=asset))['shots']
        emit(reconnected=True,sameDaemon=True,initial=result['state'],scenes=[[row['start'],row['end']] for row in rows])
        other=next(row for row in rows if row['id']!=tail['chosen']['id'] and row['end']-row['start']>=tail['length'])
        base=dict(id=k,revision=first['revision'])
        w.api('video.edit_video',dict(**base,action='lock',clip=head['clip']))
        w.deny('video.edit_video',dict(**base,action='replace',clip=head['clip'],shot=other['id']))
        w.api('video.edit_video',dict(**base,action='replace',clip=tail['clip'],shot=other['id']))
        second=wait('review')
        assert second['revision']==first['revision']+1 and second['decisions'][0]['locked']
        assert second['decisions'][-1]['chosen']['id']==other['id'] and second['preview']['stats']['hits']==9
        new=w.api('studio.open',dict(id=first['film']))
        assert new['items'][:-1]==original['items'][:-1] and new['items'][-1]['offset']!=original['items'][-1]['offset']
        w.deny('video.control_video',dict(**base,action='approve'))
        w.dock('produce')
        w.click('[data-production="'+k+'"]')
        w.wait('!!btn("确认并导出")')
        w.button('确认并导出')
        w.button('确认导出')
        done=wait('done')
        manifest=json.loads(Path(done['manifestPath']).read_text())
        assert manifest['sha256']==sha(done['outputPath'])==done['output']['hash']
        assert len(manifest['clips'])==10 and {row['source']['asset'] for row in manifest['clips']}==set(ids)
        assert set(manifest['verification']['requiredIds'])==set(ids)==set(manifest['verification']['visibleAssets'])
        assert [row['firstVisibleFrame'] for row in manifest['clips']]==list(range(0,900,90))
        main,audio=frames(done['outputPath'])
        assert (main['width'],main['height'],main['avg_frame_rate'],int(main['nb_read_frames']),float(main['duration']))==(1080,1920,'30/1',900,30.0)
        assert abs(float(main['duration'])-float(audio['duration']))<=1/30
        emit(revision=second['revision'],sameClips=9,replacedLast=True,oldRejected=True,required=10,delivered=10,verified=True,v=main,a=audio)
        if os.environ.get('TANG_SAMPLE'):
            dest=Path(os.environ['TANG_SAMPLE'])
            dest.mkdir(exist_ok=True,parents=True)
            for key in ['outputPath','manifestPath']:
                file=Path(done[key])
                target=dest/file.name
                if target.exists():
                    assert sha(target)==sha(file)
                else:
                    shutil.copyfile(file,target)
            emit(sample=manifest['file'],sha256=manifest['sha256'],firstFrames=[row['firstVisibleFrame'] for row in manifest['clips']])
        w.shot('ten-delivered')
        # Distinct from a normal window close, the explicit stop command
        # interrupts queued work and releases the daemon.
        other=w.api('video.create_video',{**opts,'name':'显式退出','title':'测试','device':'cpu'})
        k=other['id']
        w.click('.brand')
        w.button('停止后台任务并退出','.top-menu')
        w.clean()
        w.button('停止并退出','.desktop>.shade')
        until(lambda:'棠剪 · 视频工作台' not in w.x.windows().values(),timeout=15)
        until(lambda:not Path('/proc',str(pid),'exe').exists(),timeout=14)
    with UI(d,root(d)) as w:
        w.ready()
        assert w.api('video.info')['pid']!=pid
        other=w.api('video.production_status',dict(id=k))
        assert other['state']=='interrupted',other['state']
        w.api('video.control_video',dict(id=k,action='resume'))
        resumed=wait('review')
        assert not resumed.get('output')
        emit(stopped=True,interrupted=True,resumed=True)
        w.done()

def automation(d):
    from offline import speech
    with Service(d) as s:
        enable_models(s)
        src=load(s,[speech(d)])[0]
    id=src['id']
    with UI(d,root(d)) as w,Model() as m:
        w.ready()
        w.size(1420,920)
        sc='.analyze-frame'
        btn=lambda name:w.button(name,sc)
        row=' [data-source="'+id+'"]'
        w.dock('analyze')
        w.click(sc+row+' input')
        btn('调整识别参数')
        tick(w,'画面标签与中文语义检索')
        tick(w,'识别语音与字幕时间轴')
        btn('分析已选 1 项')
        w.see(sc+' .shot-card',timeout=50)
        w.shot('analysis')
        btn('字幕')
        w.wait('/早上|时间|下午/.test(query(".analyze-frame").innerText)',timeout=6)
        btn('语义搜索')
        w.label('搜索镜头','蓝色')
        btn('检索')
        w.see(sc+' .shot-card')
        w.click(sc+' .shot-card .fm-select')
        btn('智能粗剪')
        fill(w,'粗剪工程名','一日三色',sc)
        fill(w,'开场文字','测试字幕',sc)
        fill(w,'时长',1,sc)
        btn('生成选片方案')
        w.wait('!!btn("创建并打开工程")')
        w.shot('rough')
        btn('创建并打开工程')
        w.wait('query(".film-name")?.innerText.includes("一日三色")')
        f=saved(w,w.api('studio.list')[0]['id'])
        assert f['width']==1080 and f['items'][0]['length']==1000 and f['items'][0]['silent']
        w.shot('portrait')
        emit(offlineAnalysis=True,semantic=True,voice=True,draft=True)
        w.dock('batch')
        sc='.batch-frame'
        w.click(sc+row+' input')
        btn('生成封面')
        fill(w,'批处理分类','湖光',sc)
        fill(w,'命名规则','湖光海报 {序号}',sc)
        fill(w,'宽',360,sc)
        btn('保存批处理配方')
        w.select('.desktop>.shade input','湖光封面')
        w.button('保存','.desktop>.shade')
        w.shot('cover')
        btn('开始处理 · 1')
        w.see('.tasks-frame')
        until(lambda:any(a['title']=='湖光海报 001' and a['kind']=='clip' and a['width']==360 for a in w.api('snapshot')['lib']['assets']),timeout=15)
        w.dismiss('tasks')
        w.dismiss('batch')
        w.dock('batch')
        w.label('保存的配方','湖光封面')
        assert w.value('批处理分类')=='湖光'
        w.size(860,620)
        w.shot('batch-small')
        w.dock('analyze')
        w.shot('analyze-small')
        w.size(1420,920)
        emit(batchCover=True,preset=True)
        w.api('models',m.profile())
        w.dock('agent')
        # The engine commits the new provider before React consumes its
        # event. The next Enter must use the provider visible in the toolbar.
        w.wait('query(".agent-frame .chat-provider")?.textContent==="模拟模型" && !btn("配置模型",".agent-frame")')
        m.call('semantic_search',query='蓝色')
        m.script.append('已在本地找到。')
        send(w,'在本地搜索蓝色镜头')
        w.has('已在本地找到。')
        hits=next(v['hits'] for v in w.api('snapshot')['chat']['messages'] if v.get('hits'))
        n=next(i for i,r in enumerate(hits) if r['start']>0)
        w.button('查看镜头','.agent-frame',n)
        w.wait('query(".analysis-preview video")?.currentTime*1000>=arguments[0]',hits[n]['start']-60,timeout=7)
        w.dock('agent')
        m.call('create_rough_cut',numbers=[1],name='粗剪方案',seconds=1,count=1)
        send(w,'用刚才第一条镜头创建粗剪工程')
        w.wait('!!btn("确认创建工程")')
        assert len(w.api('studio.list'))==1
        w.button('确认创建工程','.agent-frame')
        w.button('打开粗剪工程','.agent-frame')
        w.wait('query(".film-name")?.innerText.includes("粗剪方案")')
        id=next(r['id'] for r in w.api('studio.list') if r['name']=='粗剪方案')
        assert saved(w,id)['items'][0]['length']==1000
        emit(agentSearch=True,preApproval=0,approvedDraft=True)
        w.done()

if __name__=="__main__":run()
