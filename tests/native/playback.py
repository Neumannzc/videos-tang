"""Measure clock start independently from WebDriver round trips and still-frame open."""
from desktop_bench import *
def trace(count,delay,rate,mute,with_audio,env):
    with tempfile.TemporaryDirectory(dir='/tmp',prefix='tang-play-') as td:
        buf=Path(td)
        with Service(buf) as s:
            f=fixture(buf,1,width=1920,height=1080,duration=4,audio=with_audio)
            s('import_assets',dict(files=[f]),True)
            s('shutdown')
            s.process.wait(timeout=10)
            s.kill()
        with Browser(buf,s.root,environment=env) as w:
            click(w,'[data-app=library]:enabled')
            for i in range(count):
                w.wait('!!document.querySelector(".open-asset")')
                result=w.async_js("""
                const params=arguments[0], marks={}, start=performance.now()
                const frame=()=>new Promise(resolve=>requestAnimationFrame(resolve))
                function mark(name){marks[name]??=Math.round(performance.now()-start)}
                document.querySelector('.open-asset').dispatchEvent(new MouseEvent('dblclick',{bubbles:true,detail:2}))
                let el
                for(let k=0;k<500;k++){
                  if(el=document.querySelector('.detail-media video'))break
                  await frame()
                }
                if(!el)throw Error("missing player")
                mark('mounted')
                for(const event of ['play','playing','loadedmetadata','loadeddata','canplay','timeupdate','waiting','seeking','seeked','ratechange','ended','error']){
                  el.addEventListener(event,()=>mark(event))
                }
                if(params.mute)document.querySelector('[title="原片静音"]').click()
                if(params.rate!==1){
                  let rate=document.querySelector('.source-controls select')
                  rate.value=String(params.rate)
                  rate.dispatchEvent(new Event("change",{bubbles:true}))
                }
                if(el.requestVideoFrameCallback){
                  function sample(t,meta){
                    if(meta.mediaTime>.03)mark('firstMotion')
                    else el.requestVideoFrameCallback(sample)
                  }
                  el.requestVideoFrameCallback(sample)
                }
                await new Promise(resolve=>setTimeout(resolve,params.delay))
                mark('clicked')
                document.querySelector('[title="播放原片"]').click()
                while(performance.now()-start<13500){
                  await frame()
                  if(el.currentTime>.05)mark('advanced')
                  if(el.ended||el.error)break
                }
                return {marks,clockMs:marks.advanced-marks.clicked,duration:el.duration,ended:el.ended,
                    finalRate:el.playbackRate,muted:el.muted,error:el.error?.message||null}
                """,dict(rate=rate,mute=mute,delay=delay))
                emit(iteration=i,withAudio=with_audio,**result)
                assert result['ended'] and result['finalRate']==rate and result['muted']==mute and not result['error']
                w.js('Array.from(document.querySelectorAll("button")).find(b=>b.innerText.trim()==="返回素材库").click()')
                w.wait('!document.querySelector(".detail-media video")')
                time.sleep(.3)
            w.quit_ui()
if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('--count',type=int,default=3)
    p.add_argument('--delay',type=int,default=0)
    p.add_argument('--rate',type=float,default=2)
    p.add_argument('--no-audio',action='store_true')
    p.add_argument('--sound',action='store_true')
    p.add_argument('--latency',type=int)
    a=p.parse_args()
    trace(a.count,a.delay,a.rate,not a.sound,not a.no_audio,
          dict(PULSE_LATENCY_MSEC=str(a.latency)) if a.latency else {})
