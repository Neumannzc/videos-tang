"""Monitor timing on the real desktop. Synthetic or local, read-only media."""
from pathlib import Path
import tempfile, statistics, math, os, sys
from harness import until
from desktop import UI, open_edit, emit
from patterns import film, item, Service, folder, load, ROOT, sha


def run(d,n,background=False,real=False):
    src=ROOT/'materials/处理示例/经典表情包出处合集/局部修复版.mp4' if real else folder()/'long.mp4'
    duration=467040 if real else 720000
    gap=duration//max(1,n)
    with Service(d) as s:
        a,=load(s,[src])
        f=film('长时间线 · 播放缩放',1280,720)
        item(f,a,length=duration,silent=real)
        if real:
            # Seek and decode a second region of the source for picture-in-picture.
            item(f,a,track=1,length=duration-30000,offset=30000,scale=32,x=30,y=-29,silent=True)
            item(f,a,track=3,kind='audio',length=duration)
        for k in range(n):
            item(f,start=k*gap,length=gap-40,track=2,textRole='subtitle',text='第 '+str(k+1)+' 句',y=27)
        f=s('studio.create',dict(film=f))
        emit(case='source',real=real,durationMs=duration,activeTracks=len(set(v['track'] for v in f['items'])),
             dimensions=[a['width'],a['height']],captions=n)
    with UI(d,d/'workspace') as w:
        open_edit(w)
        w.wait('query(".viewbox canvas")?.dataset.frame==="0"',timeout=30)
        w.button('预览静音')
        w.button('播放 空格')
        w.wait('Number(query(".monitor-range")?.value)>350',timeout=20)
        job=None
        def status():
            return next(j for j in w.api('snapshot')['lib']['jobs'] if j['id']==job['id'])
        for step,zoom in enumerate([False,True,True]+([False,True,True] if background else [])):
            if background and step==3:
                row=dict(id=f['id'],revision=f['revision'],settings=dict(start=0,end=64000,width=1920,height=1080,device='auto',reuse=True))
                job,=w.api('studio.render',dict(rows=[row]))
                until(status,lambda j:j['state']=='running',timeout=10)
            before=status()['state'] if job else None
            reads=w.async_js("""
              const zoom=arguments[0]
              let prev=performance.now(),start=prev,toggle=start+125,steps=0
              const times=[]
              for(;;){
                await new Promise(requestAnimationFrame)
                const now=performance.now()
                if(now-start>3100)break
                times.push([now-prev,Number(query('.monitor-range').value)])
                if(zoom&&now>toggle&&steps<12){
                  btn(steps%2?'缩小时间线':'放大时间线').click()
                  steps++;toggle+=225
                }
                prev=now
              }
              return {times,steps}
            """,zoom)
            times=reads['times']
            delta=[v[0] for v in times[1:]]
            after=status()['state'] if job else None
            assert all(b[1]>=a[1] for a,b in zip(times,times[1:]))
            assert not zoom or reads['steps']>=10
            emit(case='motion',version=os.environ.get('TANG_DRAG_VERSION','final'),captions=n,zooms=reads['steps'],
                 background=bool(job),jobStates=[before,after],count=len(delta),ticks=len(set(t for _,t in times)),
                 median=statistics.median(delta),p95=sorted(delta)[math.ceil(len(delta)*.95)-1],maximum=max(delta),
                 elapsed=times[-1][1]-times[0][1])
        w.button('暂停 空格')
        if job:
            done=until(status,lambda j:j['state'] not in ('running','queued'),timeout=160,delay=.5)
            assert done['state']=='done',done
            assert done['stats'].get('verifiedReuse'),done
            emit(case='background',finished=True,**done['stats'])
        w.done()
    assert sha(src)==a['sha']


if __name__=='__main__':
    background='--background' in sys.argv
    real='--real' in sys.argv
    for n in ([1500] if background or '--dense' in sys.argv or real else [1500,0]):
        with tempfile.TemporaryDirectory(prefix='tang-motion-') as td:
            run(Path(td),n,background,real)
