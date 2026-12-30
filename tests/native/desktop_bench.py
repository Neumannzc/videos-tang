"""Process-tree measurements of actual library playback and window lifecycle."""
from webdriver import *
from collections import Counter
import argparse,sys

def resource_tree(pids):
    stack=list(pids)
    seen=set()
    procs=[]
    while stack:
        pid=stack.pop()
        if pid in seen:continue
        seen.add(pid)
        path=Path('/proc')/str(pid)
        for v in (path/'task').glob('*/children'):
            try:stack.extend(map(int,v.read_text().split()))
            except OSError:pass
        try:
            lines=(path/'smaps_rollup').read_text().splitlines()
            props=dict((s.split()[0][:-1],int(s.split()[1])) for s in lines if s.startswith(('Pss:','SwapPss:')))
            fds=len(list((path/'fd').iterdir()))
            name=(path/'comm').read_text().strip()
            procs.append((name,props['Pss']/1024,props.get('SwapPss',0)/1024,fds))
        except (OSError,KeyError):pass
    return procs
def brokers(folder):
    return [p for p in (folder/'run').glob('tang-*/m-*.sock') if p.is_socket()]

def broker_closed(folder):
    until(lambda:not brokers(folder),timeout=5,delay=.03)

def memory(w,daemon):
    procs=[p for p in resource_tree([w.proc.pid,daemon]) if p[0] not in ('WebKitWebDriver','WebKitWebDrive')]
    assert any(p[0]=='tangd' for p in procs) and len(procs)>2,procs
    temp=[p for p in (w.folder/'workspace').rglob('*') if p.name.endswith('.part') or p.name.startswith('.tang-stage-')]
    sockets=brokers(w.folder)
    assert len(sockets)==1,'expected one live media socket'
    return dict(mediaSockets=len(sockets),processes=len(procs),names=dict(Counter(p[0] for p in procs)),
                partsMiB={name:round(sum(p[1] for p in procs if p[0]==name),1) for name in sorted(set(p[0] for p in procs))},
                pssMiB=round(sum(p[1] for p in procs),1),
                swapPssMiB=round(sum(p[2] for p in procs),1),fd=sum(p[3] for p in procs),temps=len(temp),
                engine=round(sum(p[1] for p in procs if p[0]=='tangd'),1))
def click(w,selector):
    w.wait('!!document.querySelector(arguments[0])',selector)
    w.js('document.querySelector(arguments[0]).click()',selector)
def ms(t):return round((time.perf_counter()-t)*1000)
def run(seconds=0,plays=8):
    with tempfile.TemporaryDirectory(dir='/tmp',prefix='tang-display-') as td:
        buf=Path(td)
        with Service(buf) as s:
            file=buf/'性能测试.mp4'
            ff('-f','lavfi','-i','testsrc2=size=1920x1080:rate=25','-f','lavfi','-i','sine=frequency=330:sample_rate=44100',
                '-t','6','-c:v','libx264','-threads','2','-pix_fmt','yuv420p','-c:a','aac',file)
            s('import_assets',dict(files=[file]),True)
            s('shutdown')
            s.process.wait(timeout=10)
            s.kill()
        t=time.perf_counter()
        with Browser(buf) as w:
            w.wait('!!window.tang && document.body.innerText.length>0')
            w.api('snapshot')
            emit(step='cold',ms=ms(t))
            w.quit_ui()
            broker_closed(buf)
        t0=time.perf_counter()
        cycle=0
        while True:
            cycle+=1
            t=time.perf_counter()
            with Browser(buf,s.root) as w:
                try:
                    w.wait('!!document.querySelector("[data-app=library]:enabled")')
                    info=w.api('video.info')
                    assert info['workspace']==s.info['workspace']
                    pid=info['pid']
                    emit(step='reopen',cycle=cycle,ms=ms(t),pid=pid)
                    time.sleep(1.2)
                    def log(step,**fields):
                        emit(step=step,cycle=cycle,elapsed=ms(t0)/1000,**fields,**memory(w,pid))
                    log('idle')
                    click(w,'[data-app=library]')
                    for i in range(1,plays+1):
                        w.wait('!!document.querySelector(".open-asset")')
                        t=time.perf_counter()
                        w.js('document.querySelector(".open-asset").click()')
                        w.wait('!!document.querySelector(".detail-media video")')
                        initial=w.js("""
                            const panel=document.querySelector(".source-controls")
                            const v=document.querySelector(".detail-media video")
                            const rate=panel.querySelector("select")
                            rate.value='2'
                            rate.dispatchEvent(new Event("change",{bubbles:true}))
                            panel.querySelector('[title="原片静音"]').click()
                            const before=[v.defaultPlaybackRate,v.playbackRate,v.muted,v.volume]
                            panel.querySelector('[title="播放原片"]').click()
                            return before
                        """)
                        assert initial==[2,2,True,0],initial
                        w.wait('document.querySelector(".detail-media video")?.currentTime>.05')
                        latency=ms(t)
                        w.wait('document.querySelector(".detail-media video").playbackRate===2 && document.querySelector(".detail-media video").muted && document.querySelector(".detail-media video").volume===0',timeout=3)
                        w.wait('document.querySelector(".detail-media video")?.ended')
                        log('played-'+str(i),latency=latency,playMs=ms(t),beforePlay=initial)
                        w.js('Array.from(document.querySelectorAll("button")).find(b=>b.innerText.trim()==="返回素材库").click()')
                        w.wait('!document.querySelector(".detail-media video")')
                        time.sleep(.3)
                    click(w,'.library-frame [title="关闭窗口"]')
                    time.sleep(2.4)
                    log('closed')
                    t=time.perf_counter()
                    w.api('pi.start')
                    duration=ms(t)
                    time.sleep(.7)
                    log('agent',ms=duration)
                    w.quit_ui()
                    broker_closed(buf)
                except TimeoutError as ex:
                    if str(ex)=="timed out":raise
                    emit(step="timeout",screen=w.text()[:800],video=w.js('let v=document.querySelector(".detail-media video");return v&&[v.readyState,v.seeking,v.ended,v.currentTime,v.paused,v.duration,v.error?.message,v.playbackRate,v.muted,v.volume]'))
                    raise
                except Exception:
                    try:emit(screen=w.text()[:900],video=w.js('let v=document.querySelector(".detail-media video");return v&&[v.readyState,v.seeking,v.ended,v.currentTime,v.paused,v.duration,v.networkState,v.error?.message,window.playError,v.playbackRate,v.muted,v.volume,document.querySelector(".source-controls select")?.value]'))
                    except:pass
                    raise
            if ms(t0)>=seconds*1000:break
        emit(step='exit',cycles=cycle,plays=cycle*plays,seconds=ms(t0)/1000,
             mediaSocketsAfter=len(brokers(buf)),desktopCloses=cycle+1)
        until(lambda:not Path(f'/proc/{pid}/exe').exists(),timeout=14,delay=.2)

if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('--soak',type=int,default=0)
    p.add_argument('--plays',type=int,default=8)
    args=p.parse_args()
    run(args.soak,args.plays)
