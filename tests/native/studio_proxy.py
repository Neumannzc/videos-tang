"""Only an already verified constant-rate proxy may assist a paused seek."""
from pathlib import Path
import tempfile
from desktop import UI, open_edit, emit
from patterns import film, item, Service, load, folder, until, stamps, expected
from visible import Screen


def run(d):
    with Service(d) as s:
        cfr,vfr=load(s,[folder()/'gop.mp4',folder()/'vfr.mp4'])
        f=film('代理异常回退',1280,720)
        item(f,cfr,length=4000)
        item(f,cfr,start=4000,length=4000,offset=2000)
        item(f,vfr,start=8000,length=4000)
        f=s('studio.create',dict(film=f))
    screen=Screen()
    try:
        with UI(d,d/'workspace') as w:
            open_edit(w)
            w.wait('query(".viewbox>canvas")?.dataset.frame==="0"')
            w.js("""
              window.proxyPaints=[]
              const canvas=query('.viewbox>canvas')
              window.watchFrames=new MutationObserver(records=>{
                if(canvas.hasAttribute('data-proxy-frame'))proxyPaints.push(+canvas.dataset.proxyFrame)
              })
              watchFrames.observe(canvas,{attributes:true,attributeFilter:['data-proxy-frame']})
            """)
            def exact(at,code):
                w.wait('query(".viewbox>canvas").dataset.frame===String(arguments[0])',at//40,timeout=25)
                r=w.js("""const b=query('.viewbox>canvas').getBoundingClientRect()
                    return [Date.now(),...[b.left,b.top,b.width,b.height].map(Math.round)]""")
                _,error=screen.latency(r,code,timeout=4200)
                assert error is None,error
                assert w.js('return proxyPaints.length')==0,w.js('return proxyPaints')
            def task(a):
                job=until(lambda:next((j for j in w.api('snapshot')['lib']['jobs']
                    if j['kind']=='proxy' and j.get('asset')==a['id'] and j['state']=='done'),None),timeout=65,delay=.18)
                assert job['proxySource']==a['sha']
                return job
            # One input event before the 300 ms automatic preparation delay.
            w.label('预览清晰度',480)
            w.label('预览进度',1120)
            exact(1120,28)
            assert task(cfr)['proxyAligned']
            w.has('代理预览')
            # Break the receipt after preparation. A new URL range request for
            # the next clip must fail closed at the media handler.
            path=d/'workspace/.tang-workspace/cache/proxy'/(cfr['sha']+'-v1.mp4')
            with path.open('r+b') as fd:
                fd.seek(75)
                val=fd.read(1)
                fd.seek(75)
                fd.write(bytes([val[0]^1]))
            w.js('proxyPaints=[]')
            w.label('预览进度',4920)
            exact(4920,73)
            w.wait('query(".m-head").innerText.includes("原片")',timeout=15)
            w.label('预览进度',9080)
            exact(9080,expected(stamps('vfr'),1080))
            assert not task(vfr)['proxyAligned']
            w.label('预览进度',10080)
            exact(10080,expected(stamps('vfr'),2080))
            assert '代理预览' not in w.js('return query(".m-head").innerText')
            emit(case='proxy-fallback',beforeReady=True,damaged=True,variable=True,exact=4)
            w.done()
    finally:screen.close()


if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='tang-proxy-') as td:run(Path(td))
