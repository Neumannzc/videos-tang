"""Pointer-to-visible-pixel test. XTEST and XGetImage on our private Xvfb only."""
from pathlib import Path
import os, statistics, tempfile, time
from desktop import UI, open_edit, saved, emit
from patterns import Service, film, item
from visible import Screen, p95


def white(screen,x,y):
    lib=screen.x
    image=lib.XGetImage(screen.d,screen.root,x,y,1,1,0xffffffff,2)
    assert image
    try:
        pixel=lib.XGetPixel(image,0,0)
        return all((pixel>>shift)&255>200 for shift in (0,8,16))
    finally:lib.XDestroyImage(image)


def run(d):
    version=os.environ.get("TANG_DRAG_VERSION","final")
    with Service(d) as s:
        f=film('长时间线 · 端到端拖动',1280,720)
        for n in range(1500):
            i=item(f,start=n*2000,length=1800,track=2,textRole='subtitle',text='中' if not n else '第 %d 句'%n)
            if n==0:i['style'].update(background='#ffffff',box=100,stroke=0,shadow=False,size=7)
        f=s('studio.create',dict(film=f))
    with UI(d,d/'workspace') as w:
        open_edit(w)
        w.wait('query(".viewbox>canvas")?.dataset.frame==="0"',timeout=35)
        w.js('query(".lane-clip.text").dispatchEvent(new MouseEvent("dblclick",{bubbles:true}))')
        w.see('.lane-clip.selected')
        w.wait('query(".viewbox>canvas").dataset.frame==="0"')
        x,y,width=w.js("""const r=query('.viewbox>canvas').getBoundingClientRect()
          return [Math.round(r.x+r.width/2),Math.round(r.y+r.height/2),r.width]""")
        count=w.js('return document.querySelectorAll(".lane-clip").length')
        w.x.focus()
        w.x.move(x,y)
        time.sleep(.36)
        samples=[]
        screen=Screen()
        try:
            assert white(screen,x,y),(x,y,width)
            w.x.press(True)
            time.sleep(.12)
            for ratio in [.105,.21,.105,0,-.105,-.21,-.105,0]*3+[.20]:
                goal=x+round(ratio*width)
                assert not white(screen,goal,y)
                start=time.perf_counter()
                w.x.move(goal,y)
                while not white(screen,goal,y):
                    delay=time.perf_counter()-start
                    assert delay<6,(version,len(samples),ratio,w.text()[-300:])
                    time.sleep(.002)
                samples.append(round((time.perf_counter()-start)*1000,1))
        finally:
            w.x.press(False)
            screen.close()
        w.wait('document.querySelector(".save-stamp")?.textContent.includes("已保存")',timeout=25)
        w.wait('query(".viewbox>canvas")?.dataset.frame==="0"',timeout=25)
        out=saved(w,f['id'])
        pos=out['items'][0]['x']
        writes=out['revision']-f['revision']
        assert abs(pos-20)<.4 and out['items'][1:]==f['items'][1:],(pos,writes)
        assert writes==1 if version=='final' else writes>=20,writes
        emit(case='monitor-drag',version=version,captions=1500,nodes=count,width=width,steps=len(samples),
             median=statistics.median(samples),p95=p95(samples),maximum=max(samples),writes=writes,position=pos,ms=samples)
        w.done()


if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='tang-drag-') as td:run(Path(td))
