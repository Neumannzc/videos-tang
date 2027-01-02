"""Non-modal microphone flow under test-only displays and private audio servers."""
from desktop import UI,saved,emit
from webdriver import Browser
from patterns import film,item,load,Service,folder
from pathlib import Path
import os,tempfile,time,statistics,sys,math,base64,io
from patterns import value


class Session(UI):
    def __init__(self,*args,**kwargs):
        self.x=None
        Browser.__init__(self,*args,**kwargs)
        self.bind_document()


def create(d,duration):
    with Service(d) as s:
        asset,=load(s,[folder()/'long.mp4'])
        f=film('跟画面旁白时钟',640,360)
        item(f,asset,length=duration+1200)
        return s('studio.create',dict(film=f))


def prepare(w):
    w.ready()
    if w.x:w.size(1420,920)
    w.dock('studio')
    w.see('.viewbox canvas')
    w.label('预览进度',1200)
    w.wait('query(".viewbox>canvas")?.dataset.frame==="30"',timeout=30)


def begin(w,at=1200,before_start=None):
    w.label('预览进度',at)
    w.wait('query(".viewbox>canvas").dataset.frame===String(arguments[0])',round(at/40),timeout=20)
    w.button('录制旁白')
    w.see('[aria-label=跟画面录音]')
    assert not w.js('return query("[aria-label=跟画面录音]").checked')
    w.click('[aria-label=跟画面录音]')
    w.wait('query("[aria-label=跟画面录音]").checked')
    assert w.js("""const r=query('.voice-bar').getBoundingClientRect(),b=query('.viewbox').getBoundingClientRect()
        return r.bottom<=b.top && !query('.studio-frame .m-layer') && r.width>=query('.voice-bar').scrollWidth-1""")
    # Only the separate clock diagnostic samples the DOM on every frame.
    w.js('window.observeTake?.()')
    if before_start:before_start(w)
    w.button('开始录音')
    w.wait('!!(btn("完成并插入")||query(".voice-bar [role=alert]"))',timeout=30)
    # A successful take has no alert. Keep the WebDriver result serializable.
    return w.js('return query(".voice-bar [role=alert]")?.innerText ?? ""')


def visible(w,seconds):
    # The monitor is cross-origin. Read the actual private WebKit screenshot.
    x,y,width,height=w.js("""const r=query('.viewbox>canvas').getBoundingClientRect()
        return [r.x,r.y,r.width,r.height]""")
    out=[]
    if os.environ.get("TANG_PRIVATE_XVFB")=="1":
        from visible import Screen
        s=Screen()
        rect=list(map(round,[x,y,width,height]))
        deadline=time.monotonic()+seconds
        try:
            while time.monotonic()<deadline:
                at=int(w.value('预览进度'))
                out.append([at,s.read(*rect,False)[0]])
                time.sleep(.024)
        finally:s.close()
        return out
    from PIL import Image
    until_time=time.monotonic()+seconds
    while time.monotonic()<until_time:
        at=int(w.value('预览进度'))
        raw=base64.b64decode(w.request(w.session+'/screenshot'))
        with Image.open(io.BytesIO(raw)) as shot:
            code=value([shot.getpixel((int(x+(k+.5)*width/20),int(y+.32*height)))[0] for k in range(20)])
        out.append([at,code])
        time.sleep(.015)
    return out


def results(w,f,seconds,screen):
    w.wait('!!(query(".lane-clip.audio")||query(".voice-bar [role=alert]")||(!query(".voice-bar")&&!!query(".save-stamp")))',timeout=85)
    error=w.js('return query(".voice-bar [role=alert]")?.innerText ?? ""')
    assert not error,error
    w.gone('.voice-bar')
    doc=saved(w,f['id'])
    clips=[i for i in doc['items'] if i['kind']=='audio']
    assert len(clips)==1,clips
    v=clips[0]
    assert w.js('return !!btn("预览静音")')
    valid=[[at,frame] for at,frame in screen if frame>=0]
    assert valid,screen[:15]
    lag=sorted(at-frame*40 for at,frame in valid)
    absolute=sorted(map(abs,lag))
    readings=dict(samples=len(screen),failed=len(screen)-len(valid),first=valid[:9],last=valid[-5:],
           min=min(n for at,n in valid),backwards=sum(n<v[1] for v,(_,n) in zip(valid,valid[1:])),
           unique=len(set(n for at,n in valid)),medianVideoLag=statistics.median(lag),p95VideoLag=lag[math.ceil(.95*len(lag))-1],
           medianAbsLag=statistics.median(absolute),p95AbsLag=absolute[math.ceil(.95*len(lag))-1],maxAbsLag=max(absolute))
    data=dict(case='voice',session=os.environ['GDK_BACKEND'],requestedMs=seconds*1000,insertedMs=v['start'],
              lengthMs=v['length'],startError=v['start']-1200,endError=v['start']+v['length']-1200-seconds*1000,**readings)
    emit(**data)
    assert data['startError']==0 and abs(data['endError'])<=40,data
    assert readings['min']>=30 and readings['unique']>4,data
    return data


def close_test_audio(w):
    # The next take must not start while WebKit is still releasing the
    # previous test stream. Return a concrete value through WebDriver.
    state=w.async_js('await window.testContext.close(); return window.testContext.state')
    assert state=='closed',state


def switch_during_take(w,f):
    for action in ('library','minimize'):
        before={a['id'] for a in w.api('snapshot')['lib']['assets']}
        if action=='library':
            w.button('录制旁白')
            w.button('开始录音')
            w.wait('!!btn("完成并插入")')
            time.sleep(.8)
            w.dock('library')
        else:
            error=begin(w)
            assert not error,error
            w.wait('Number(query(".monitor-range").value)>1780')
            w.button('最小化窗口','.studio-frame')
        w.wait('testTrack.readyState==="ended" && !document.querySelector(".voice-bar")')
        record,=[a for a in w.api('snapshot')['lib']['assets'] if a['id'] not in before]
        assert record['topic']=='录音' and record['audio'] and record['duration']>300,record
        w.dock('studio')
        assert saved(w,f['id'],f['revision'])['items']==f['items']
        close_test_audio(w)
        emit(case=action,recordingMs=record['duration'],inserted=False,released=True)


def run(d,seconds,mode):
    assert os.environ.get('TANG_PRIVATE_WAYLAND')=='1' or os.environ.get('TANG_PRIVATE_XVFB')=='1'
    assert os.environ.get('TANG_TEST_PULSE')=='1'
    assert os.environ['PULSE_SERVER'].startswith(('unix:/tmp/tang-pw-','unix:/tmp/tang-sound-'))
    f=create(d,seconds*1000)
    driver=Session if os.environ.get('TANG_PRIVATE_WAYLAND')=='1' else UI
    # The synthetic stream and software compositor must not request real-time
    # scheduling from the host's system bus. Keep the live input path intact.
    environment={'DBUS_SYSTEM_BUS_ADDRESS':'unix:path=/nonexistent/tang-test-system'} if mode=='fake' else None
    with driver(d,d/'workspace',environment=environment) as w:
        prepare(w)
        if mode=='fake':
            assert w.js("""
            window.kind='reject'
            window.mock=async()=>{
              if(kind==='reject')throw new DOMException('test denied','NotAllowedError')
              if(kind==='pending')await new Promise(resolve=>window.grantLater=resolve)
              const audio=window.testContext=new AudioContext({sampleRate:48000})
              await audio.resume()
              const gain=audio.createGain(),osc=audio.createOscillator(),dest=audio.createMediaStreamDestination()
              gain.gain.value=.10;osc.frequency.value=755;osc.connect(gain);gain.connect(dest);osc.start()
              window.testTrack=dest.stream.getAudioTracks()[0]
              return dest.stream
            }
            Object.defineProperty(navigator,'mediaDevices',{value:{getUserMedia:mock}})
            return navigator.mediaDevices.getUserMedia===mock
            """)
            error=begin(w)
            assert error and 'test denied' in error,error
            w.button('取消','.voice-bar')
            w.gone('.voice-bar')
            # Permission can arrive after the recording UI has been closed.
            w.js("kind='pending'")
            w.button('录制旁白')
            w.click('[aria-label=跟画面录音]')
            w.button('开始录音')
            w.wait('typeof window.grantLater==="function"')
            w.button('取消','.voice-bar')
            w.gone('.voice-bar')
            w.js('grantLater()')
            w.wait('window.testTrack?.readyState==="ended"')
            assert saved(w,f['id'])['revision']==f['revision']
            assert len(w.api('snapshot')['lib']['assets'])==1
            close_test_audio(w)
            w.js("kind='audio'")
            for case in ['cancel','escape','disconnect']:
                error=begin(w)
                assert not error,error
                w.wait('Number(query(".monitor-range").value)>1500',timeout=8)
                if case=='disconnect':
                    w.js("testTrack.dispatchEvent(new Event('ended'))")
                    w.has('录音设备已中断')
                if case=='escape':
                    if w.x:
                        w.x.focus()
                        w.x.key('Escape')
                    else:w.js('window.dispatchEvent(new KeyboardEvent("keydown",{key:"Escape",bubbles:true}))')
                else:w.button('取消','.voice-bar')
                w.gone('.voice-bar')
                assert w.js('return testTrack.readyState==="ended"&&!!btn("预览静音")')
                assert saved(w,f['id'])['revision']==f['revision']
                assert len(w.api('snapshot')['lib']['assets'])==1
                close_test_audio(w)
            emit(case='aborts',denied=True,cancelled=True,lateGrant=True,escape=True,deviceLost=True,released=True,unchanged=True)
            switch_during_take(w,f)
            w.button('预览静音')
            if w.x:w.size(860,620)
            error=begin(w)
            assert not error,error
            w.wait('Number(query(".monitor-range").value)>1780')
            w.see('[title="录音时静音"]')
            stop=w.js('const ms=+query(".monitor-range").value;btn("完成并插入").click();return ms')
            w.gone('.voice-bar',timeout=30)
            assert w.js('return testTrack.readyState==="ended"&&!!btn("恢复监听")')
            w.wait('document.querySelector(".save-stamp")?.textContent.includes("已保存")')
            inserted=[i for i in w.api('studio.open',dict(id=f['id']))['items'] if i['kind']=='audio']
            assert len(inserted)==1 and inserted[0]['start']==1200,inserted
            length=inserted[0]['length']
            assert 0<length<seconds*1000 and abs(length-(stop-1200))<200,(stop,length)
            close_test_audio(w)
            w.button('恢复监听')
            # Saving the inserted clip can finish before the still is painted.
            w.wait('!!btn("预览静音") && query(".viewbox>canvas")?.dataset.frame==="30"',timeout=20)
            if w.x:w.size(1420,920)
            w.button('撤销 Ctrl+Z')
            assert saved(w,f['id'])['items']==f['items']
            emit(case='manual-stop',length=length,lastCursor=stop,restoredMute=True,undo=True)
            # Inject the worklet warning on a real test take. The worklet's
            # own gap and overlap checks run in voice-input.test.mjs.
            prior=saved(w,f['id'])
            before={a['id'] for a in w.api('snapshot')['lib']['assets']}
            w.js("""
              const Native=window.AudioWorkletNode
              window.AudioWorkletNode=class extends Native{
                constructor(...args){
                  super(...args)
                  window.testPort=this.port
                  window.AudioWorkletNode=Native
                }
              }
            """)
            error=begin(w)
            assert not error,error
            w.wait('Number(query(".monitor-range").value)>1730')
            w.js("testPort.dispatchEvent(new MessageEvent('message',{data:{clockError:true}}))")
            w.has('录音时钟中断')
            w.button('完成并保存')
            w.gone('.voice-bar',timeout=30)
            w.has('未自动插入')
            assert w.js('return testTrack.readyState==="ended"&&!query(".lane-clip.audio")')
            assert saved(w,f['id'])['revision']==prior['revision']
            record,=[a for a in w.api('snapshot')['lib']['assets'] if a['id'] not in before]
            assert record['topic']=='录音' and record['duration']>300,record
            close_test_audio(w)
            emit(case='clock-error',saved=True,inserted=False,unchanged=True,released=True)
        error=begin(w)
        assert not error,error
        emit(case='started',seconds=seconds,mode=mode)
        screen=visible(w,min(seconds-.55,2))
        w.shot('voice-'+mode+'-'+os.environ['GDK_BACKEND'])
        if seconds>40:
            for elapsed in range(60,seconds,60):
                w.wait('Number(query(".monitor-range").value)>=arguments[0] || !query(".voice-bar")',1200+elapsed*1000,timeout=90)
                emit(case='elapsed',at=w.value('预览进度'))
        results(w,f,seconds,screen)
        if mode=='fake':
            assert w.js('return testTrack.readyState==="ended"')
            close_test_audio(w)
        w.done()


if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='tang-voice-') as td:
        run(Path(td),int(sys.argv[1]) if len(sys.argv)>1 else 3,sys.argv[2] if len(sys.argv)>2 else 'fake')
