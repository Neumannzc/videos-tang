"""12-minute, 1,500-caption real desktop scenario. No injected product code."""
from pathlib import Path
import tempfile
from desktop import UI, open_edit, saved, key, emit
from patterns import film, item, Service, folder, load


def run(d):
    with Service(d) as s:
        src,=load(s,[folder()/'long.mp4'])
        f=film('长时间线 · 字幕校对',1280,720)
        item(f,src,length=720000)
        for n in range(1500):
            item(f,start=n*480,length=440,track=2,textRole='subtitle',text='第 '+str(n+1)+' 句',y=27)
        f=s('studio.create',dict(film=f))
    last=f['items'][-1]
    with UI(d,d/'workspace') as w:
        open_edit(w)
        w.wait('query(".viewbox canvas")?.dataset.frame==="0"',timeout=22)
        w.button('字幕','.bin-tabs')
        w.wait('!!query(".cue-list button")')
        counts=w.js('return [".cue-list button",".lane-clip"].map(s=>document.querySelectorAll(s).length)')
        assert all(0<n<100 for n in counts),counts
        w.js('query(".cue-list").scrollTop=query(".cue-list").scrollHeight')
        w.click('[data-cue="'+last['id']+'"]')
        w.wait('!!query(".lane-clip.selected")')
        w.wait('query(".viewbox canvas")?.dataset.frame==="17988"',timeout=25)
        assert w.value('字幕内容')==last['text']
        assert w.js('return query(".lane-clip.selected").dataset.clip')==last['id']
        w.shot('long-end')
        w.js("""
          const rail=query(".rail-scroll")
          rail.scrollLeft=0
        """)
        w.wait('!query(".lane-clip.selected")&&!!query(".lane-clip.text")')
        w.js("""query(".lane-clip.text").dispatchEvent(new PointerEvent('pointerdown',{bubbles:true,button:0,ctrlKey:true}))""")
        w.has('已选 2 个片段')
        w.js('query(".rail-scroll").scrollLeft=query(".rail-scroll").scrollWidth')
        w.wait('query(".lane-clip.selected")?.dataset.clip===arguments[0]',last['id'])
        w.has('已选 2 个片段')
        w.js('query(".rail-scroll").scrollLeft=0')
        w.wait('query(".lane-clip.selected")?.dataset.clip===arguments[0]',f['items'][1]['id'])
        w.js("""
           const a=query('.lane-clip.text'),r=a.getBoundingClientRect()
           const start=r.x+1,end=start+80,y=r.top+9
           a.dispatchEvent(new PointerEvent('pointerdown',{bubbles:true,altKey:true,clientX:start,clientY:y}))
           window.dispatchEvent(new PointerEvent('pointermove',{bubbles:true,clientX:end,clientY:y+20}))
           window.dispatchEvent(new PointerEvent('pointerup',{bubbles:true,clientX:end,clientY:y+20}))
        """)
        w.has('已选 3 个片段')
        key(w,'Escape')
        key(w,'Home')
        w.wait('query(".viewbox canvas")?.dataset.frame==="0"',timeout=20)
        w.button('预览静音')
        w.button('播放 空格')
        w.wait('Number(query(".monitor-range").value)>240')
        playback=w.async_js("""
          const reads=[],begin=performance.now()
          let t0=begin
          while(performance.now()-begin<2700){
            const t=await new Promise(requestAnimationFrame)
            reads.push([t-t0,Number(query('.monitor-range').value)])
            if(reads.length%10===1)btn(reads.length%20===1?'放大时间线':'缩小时间线').click()
            t0=t
          }
          return reads
        """)
        w.button('暂停 空格')
        assert playback[-1][1]-playback[0][1]>1750,playback[-1]
        assert saved(w,f['id'])['revision']==f['revision']
        emit(case='long',duration=720000,captions=1500,counts=counts,multi=True,marquee=True,lastFrame=17988,
             zoomEvents=(len(playback)+9)//10,clockDelta=playback[-1][1]-playback[0][1],
             frameIntervalP95=sorted(r[0] for r in playback)[int(len(playback)*.95)],
             frameIntervalMax=max(r[0] for r in playback))
        # Faster and slower displays can finish the loop at different zooms.
        # Measure an actual 440 ms cue to check pixels/second before dragging.
        def pixels():
            return w.js('return query(".lane-clip.text")?.getBoundingClientRect().width/.44')
        def at_scale(value):
            w.wait('Math.abs(query(".lane-clip.text")?.getBoundingClientRect().width/.44-arguments[0])<.1',value)
            w.async_js('await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))')
        def to_end():
            w.js('const e=query(".rail-scroll");e.scrollTop=0;e.scrollLeft=e.scrollWidth')
            w.see('.lane-clip.video .clip-edge.r')
        if pixels()<100:w.button('放大时间线')
        at_scale(121.6)
        to_end()
        w.drag('.lane-clip.video .clip-edge.r',-76,0)
        close=saved(w,f['id'])['items'][0]['length']
        assert close==719360,close
        key(w,'Control_L','z')
        assert saved(w,f['id'])['items']==f['items']
        w.button('缩小时间线')
        at_scale(76)
        # Only the true ends of the original video may show trim handles.
        w.js('query(".rail-scroll").scrollLeft=27000')
        w.wait('!query(".lane-clip.video .clip-edge")&&query(".lane-clip.video").clientWidth<4000')
        to_end()
        assert not w.js('return !!query(".lane-clip.video .clip-edge.l")')
        w.drag('.lane-clip.video .clip-edge.r',-76,0)
        trimmed=saved(w,f['id'])
        assert trimmed['items'][0]['length']==719000,trimmed['items'][0]['length']
        w.js('query(".rail-scroll").scrollLeft=0')
        w.see('.lane-clip.video .clip-edge.l')
        key(w,'Control_L','z')
        assert saved(w,f['id'])['items']==f['items']
        w.wait('query(".rail-scroll").scrollLeft<500')
        w.js('query(".rail-scroll").scrollLeft=query(".rail-scroll").scrollWidth')
        w.see('[data-clip="'+last['id']+'"]')
        w.js('query(arguments[0]).dispatchEvent(new MouseEvent("dblclick",{bubbles:true}))','[data-clip="'+last['id']+'"]')
        w.wait('query(".cue-list .selected")?.dataset.cue===arguments[0]',last['id'])
        w.label('字幕内容','最后一句的位置')
        saved(w,f['id'])
        w.js('query(".rail-scroll").scrollLeft=0;query(".cue-list").scrollTop=0')
        w.gone('.lane-clip.selected')
        key(w,'Control_L','z')
        w.wait('query(".lane-clip.selected")?.dataset.clip===arguments[0]',last['id'])
        w.wait('query(".cue-list .selected")?.dataset.cue===arguments[0]',last['id'])
        assert saved(w,f['id'])['items']==f['items']
        emit(case='long-edge',zoomedEnd=close,endTrim=719000,undo=True,restoredFocus=True,noFalseHandles=True)
        # 71 px / 76 px per second gives a raw endpoint of 719065.8 ms.
        # The adjacent cue at 719040 ms wins with snapping; the closest
        # 25 fps frame on its own is 719080 ms. Verify both after scrolling.
        endpoints=[]
        for snap in (True,False):
            if not snap:w.button('自动吸附 S')
            to_end()
            w.drag('.lane-clip.video .clip-edge.r',-71,0)
            endpoints.append(saved(w,f['id'])['items'][0]['length'])
            key(w,'Control_L','z')
            assert saved(w,f['id'])['items']==f['items']
        assert endpoints==[719040,719080],endpoints
        emit(case='snap',atCue=endpoints[0],atFrame=endpoints[1],undo=True)
        w.done()


if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='tang-long-') as td:
        run(Path(td))
