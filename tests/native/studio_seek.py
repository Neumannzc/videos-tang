"""Time the first correct displayed frame, then the decoded original.
Uses automatic proxy preparation in the actual monitor. No imported proxy.
"""
import random, statistics, tempfile, time
from pathlib import Path
from desktop import UI, open_edit, saved, key, emit
from visible import Screen,p95
from patterns import film, item, Service, load, folder, until


def run(d):
    with Service(d) as s:
        a,=load(s,[folder()/'uhd.mp4'])
        f=film('原片落点与悬停',1920,1080)
        item(f,a,length=12000)
        f=s('studio.create',dict(film=f))
    screen=Screen()
    daemon=None
    try:
        with UI(d,d/'workspace') as w:
            open_edit(w)
            daemon=Path('/proc',str(w.api('video.info')['pid']),'exe')
            assert daemon.exists()
            w.see('.lane-clip.video')
            w.label('预览清晰度',480)
            w.wait('query(".viewbox canvas")?.dataset.frame==="0"&&query(".viewbox canvas").width===480',timeout=30)
            w.has('代理预览',timeout=80)
            jobs=[j for j in w.api('snapshot')['lib']['jobs'] if j['kind']=='proxy']
            assert jobs and jobs[0]['proxyAligned'] and jobs[0]['proxySource']==a['sha'],jobs
            emit(case='automatic-proxy',prepared=True,source=[a['width'],a['height']],resolution=480)
            w.js("""
                const main=query('.viewbox>canvas')
                window.points=[]
                window.observer=new MutationObserver(records=>{
                  for(const r of records){
                    const frame=main.getAttribute(r.attributeName)
                    if(frame!=null)points.push([r.attributeName,+frame,Date.now()])
                  }
                })
                observer.observe(main,{attributes:true,attributeFilter:['data-frame','data-proxy-frame']})
            """)
            target=random.Random(2604).sample(range(5,298),24)
            results={False:[],True:[]}
            proxy=True
            previous=0
            for enabled,part in [(False,0),(True,0),(True,12),(False,12)]:
                if enabled!=proxy:
                    w.button('后台预览')
                    w.click('.zone-pop .tick input')
                    w.button('收起后台预览')
                    if enabled:w.has('代理预览',timeout=60)
                    else:w.wait('!document.body.innerText.includes("代理预览")')
                    # Wait for the popover to actually leave the framebuffer.
                    # Its background covers the guard bits even after DOM removal.
                    bounds=w.js("""const r=query('.viewbox>canvas').getBoundingClientRect()
                      return [Date.now(),...[r.left,r.top,r.width,r.height].map(Math.round)]""")
                    _,blocked=screen.latency(bounds,previous)
                    assert not blocked,blocked
                    proxy=enabled
                for n in [1]+target[part:part+12]:
                    loc=w.js("""
                     const el=query('.monitor-range'),r=query('.viewbox>canvas').getBoundingClientRect()
                     window.points=[]
                     const when=Date.now()
                     Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(el,arguments[0])
                     el.dispatchEvent(new Event('input',{bubbles:true}))
                     return [when,...[r.left,r.top,r.width,r.height].map(Math.round)]
                    """,n*40)
                    # Inspect every distinct picture while waiting, including the interim proxy.
                    # A stale picture followed by a correct still is still a visible error.
                    unexpected=set()
                    while True:
                        frame,_=screen.read(*loc[1:],False)
                        latency=round(time.time_ns()/1e6-loc[0],1)
                        if frame==n:break
                        if frame!=previous:unexpected.add(frame)
                        assert latency<6000,(enabled,n,frame,w.js('return points'))
                        time.sleep(.002)
                    assert not unexpected,(enabled,n,previous,unexpected,w.js('return points'))
                    previous=n
                    w.wait('query(".viewbox>canvas").dataset.frame===String(arguments[0])',n,timeout=8)
                    events=w.js("return points")
                    assert events[-1][0]=='data-frame' and all(i[1]==n for i in events),events
                    assert enabled or len(events)==1,events
                    # Independently read pixels after the exact frame has been presented.
                    w.async_js("await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))")
                    exact,failed=screen.latency(loc,n,timeout=6500)
                    assert not failed,failed
                    if n!=1:results[enabled].append(dict(frame=n,first=latency,verified=events[-1][-1]-loc[0],
                       confirmedVisible=exact,proxy=events[0][0]=='data-proxy-frame'))
                emit(case='round',enabled=enabled,points=results[enabled][-12:])
            for enabled,points in results.items():
                first=[r['first'] for r in points]
                exact=[r['verified'] for r in points]
                emit(case='seek',enabled=enabled,count=len(points),proxyFrames=sum(r['proxy'] for r in points),
                     median=statistics.median(first),p95=p95(first),maximum=max(first),
                     originalMedian=statistics.median(exact),originalP95=p95(exact))
                assert len(points)==24 and (not enabled or any(r['proxy'] for r in points)),points
            w.button('后台预览')
            w.click('.zone-pop .tick input')
            w.button('收起后台预览')
            w.has('代理预览',timeout=60)
            w.async_js("""
              const el=query('.monitor-range')
              for(const ms of [440,5040,11200,5200,1120,8920,5600,3000,3240,2000]){
                Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(el,ms)
                el.dispatchEvent(new Event('input',{bubbles:true}))
                await new Promise(r=>setTimeout(r,25))
              }
            """)
            w.wait('query(".viewbox>canvas").dataset.frame==="50"')
            time.sleep(.25)
            assert screen.read(*loc[1:],False)[0]==50
            w.js("""
              window.overAt=ms=>{
                const ticks=query('.ticks'),b=ticks.getBoundingClientRect()
                ticks.dispatchEvent(new PointerEvent('pointermove',{clientX:b.left+ms*.076,clientY:b.top+4,bubbles:true}))
              }
              overAt(7000)
            """)
            w.wait('!!query(".hover-frame:not([hidden])")')
            assert w.value('预览进度')=='2000'
            assert w.js('return !query(".hover-needle").hidden && Math.abs(+query(".hover-frame").dataset.hoverTime-7000)<41')
            w.shot('hover')
            w.async_js("""
                overAt(5400)
                await new Promise(r=>setTimeout(r,67))
                overAt(3200); overAt(7520)
                query('.rail-scroll').dispatchEvent(new PointerEvent('pointerout',{bubbles:true,relatedTarget:document.body}))
            """)
            time.sleep(.55)
            assert w.js('return !query(".hover-frame:not([hidden])")&&!query(".hover-needle")')
            assert screen.read(*loc[1:],False)[0]==50
            w.js('overAt(5400)')
            w.wait('!!query(".hover-frame:not([hidden])")')
            key(w,'Control_L','b')
            parts=saved(w,f['id'])['items']
            assert [i['start'] for i in parts]==[0,2000],parts
            emit(case='hover',rapidSeeks=10,restoredFrame=50,lateIgnored=True,splitAt=2000)
            w.done()
    finally:
        screen.close()
        # The split starts thumbnail work that can outlive the window and
        # recreate the cache after TemporaryDirectory removes the workspace.
        if daemon is not None:
            until(lambda:not daemon.exists(),timeout=20,delay=.1)
    emit(case='cleanup',daemonExited=True)


if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='tang-seek-') as td:
        run(Path(td))
