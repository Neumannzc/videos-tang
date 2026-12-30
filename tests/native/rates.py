"""Exercise the visible speed and sound controls in the actual WebKit player.

A pre-play choice must apply before play(), including clips shorter than
350 ms. Check elapsed playback against the media clock, independently of
the values exposed by the DOM. No direct writes to the media element.
"""
from desktop_bench import BIN, Browser, Service, Path, click, emit, fixture, sha
import argparse
import tempfile

RATES=(2, .5, .75, 1, 1.25, 1.5)
SHORT=[(2,True,False,0)]
REGULAR=[*((rate,i%2==0,False,0) for i,rate in enumerate(RATES)),
         (1,True,True,0),(1,False,False,580),(1.5,True,False,580)]
STRESS=('loaded','early','short','normal','pause','burst')
START="""
const v=document.querySelector('.detail-media video')
const panel=document.querySelector('.source-controls')
const rate=panel.querySelector('select')
const change=x=>{
  rate.value=String(x)
  rate.dispatchEvent(new Event('change',{bubbles:true}))
}
const click=title=>panel.querySelector('[title="'+title+'"]').click()
const {speed,silent,hot,jump,scenario}=arguments[0]
const samples=[],events=[],starts=[]
for(const name of ['play','playing','pause','ended','error']){
  v.addEventListener(name,()=>events.push([name,v.playbackRate]))
}
v.addEventListener('play',()=>starts.push(Math.round(v.currentTime*1000)))
const begin=performance.now()
async function until(ok){
  do {
    if(v.error||performance.now()-begin>16000)throw Error('media stalled: '+JSON.stringify({events,switches,now:state(),seeking:v.seeking,ready:v.readyState,ended:v.ended}))
    await new Promise(resolve=>requestAnimationFrame(resolve))
  } while(!ok())
}
function state(){
  return {position:Math.round(v.currentTime*1000),rate:v.playbackRate,base:v.defaultPlaybackRate,
          muted:v.muted,gain:v.volume,paused:v.paused}
}
change(speed)
if(silent)click('原片静音')
if(jump){
  const bar=panel.querySelector('.source-position')
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(bar,jump)
  bar.dispatchEvent(new Event('input',{bubbles:true}))
}
const selection=state()
click('播放原片')
const switches=[]
if(hot){
  if(scenario==='loaded')await until(()=>v.readyState>=3)
  else await until(()=>v.currentTime>({early:.015,short:.065}[scenario]??.35))
  if(scenario==='burst'){change(1.5);change(2)}
  change(1.25)
  await until(()=>!v.paused&&v.playbackRate===1.25&&v.currentTime>(scenario==='short' ? .45 : .84))
  switches.push(state())
  click('暂停原片')
  await until(()=>v.paused&&panel.querySelector('[title="播放原片"]'))
  if(scenario==='pause')await new Promise(resolve=>setTimeout(resolve,300))
  if(scenario==='burst')change(.5)
  change(.75)
  switches.push(state())
  click('恢复原声')
  click('播放原片')
  await until(()=>!v.paused&&v.currentTime>1.32)
  switches.push(state())
  change(2)
  await until(()=>!v.paused&&v.playbackRate===2&&v.currentTime>1.94)
  switches.push(state())
}
await until(()=>{
  const position=v.currentTime
  if(position>=.2&&position<v.duration-.2)samples.push([performance.now(),position])
  return v.ended && events.at(-1)?.[0]==='ended'
})
const [a,x]=samples[0]||[0,0], [b,y]=samples.at(-1)||[0,0]
return {selection,events,starts,switches,duration:Math.round(v.duration*1000),final:state(),elapsedMs:Math.round(performance.now()-begin),
        wallMs:Math.round(b-a),mediaMs:Math.round(1000*(y-x))}
"""


def check(row):
    speed,muted,hot=row['speed'],row['silent'],row['hot']
    pre=row['selection']
    assert pre['rate']==pre['base']==speed and pre['paused'] and pre['position']==0,row
    assert pre['muted']==muted and pre['gain']==int(not muted),row
    assert row['events'][:2]==[['play',speed],['playing',speed]],row
    assert abs(row['starts'][0]-row['jump'])<120,row
    assert row['events'][-1]==['ended',2 if hot else speed],row
    end=row['final']
    assert end['paused'] and end['position']==row['duration'],row
    assert end['muted']==(muted and not hot) and end['gain']==int(not end['muted']),row
    if hot:
        steps=row['switches']
        assert [s['base'] for s in steps]==[1.25,.75,.75,2],row
        assert [s['rate'] for s in steps if not s['paused']]==[1.25,.75,2],row
        assert [s['paused'] for s in steps]==[False,True,False,False],row
        assert [s['muted'] for s in steps]==[True,True,False,False],row
        assert [s['gain'] for s in steps]==[0,0,1,1],row
        assert steps[0]['position']<=steps[1]['position']<steps[2]['position']<steps[3]['position'],row
    elif row['jump']:
        assert row['mediaMs']>=1700 and row['wallMs']>0,row
    elif row['duration']>350:
        assert row['mediaMs']>=row['duration']*.7 and row['wallMs']>0,row
        assert abs(row['mediaMs']/row['wallMs']/speed-1)<.1,row


def verify(rows):
    assert [(r['speed'],r['silent'],r['hot'],r['jump']) for r in rows]==SHORT+REGULAR
    assert rows[0]['duration']==280 and all(r['duration']==3200 for r in rows[1:])
    for row in rows:
        check(row)


def verify_stress(rows,digest):
    assert rows[0]['sha256']==digest
    scenarios=STRESS*rows[0]['rounds']
    assert len(scenarios)>=60
    assert [r['scenario'] for r in rows[1:]]==list(scenarios)
    for row in rows[1:]:
        assert row['hot'] and row['duration']==3200 and row['elapsedMs']>0
        check(row)


def run(short,rounds=0):
    with tempfile.TemporaryDirectory(dir='/tmp',prefix='tang-speeds-') as td:
        root=Path(td)
        with Service(root) as s:
            path=fixture(root,0,1920,1080,duration=.28 if short else 3.2)
            s('import_assets',dict(files=[path]),True)
            s('shutdown')
            s.process.wait(timeout=10)
            s.kill()
        with Browser(root,s.root) as w:
            click(w,'[data-app=library]:enabled')
            cases=SHORT if short else REGULAR
            if rounds:
                cases=[(1,True,True,0)]*len(STRESS)*rounds
                emit(sha256=sha(BIN/'tang-video'),rounds=rounds)
            for i,(speed,silent,hot,jump) in enumerate(cases):
                click(w,'.open-asset')
                w.wait('!!document.querySelector(".detail-media video")')
                args=dict(speed=speed,silent=silent,hot=hot,jump=jump)
                if rounds:args.update(scenario=STRESS[i%len(STRESS)])
                row={**args,**w.async_js(START,args)}
                emit(**row)
                check(row)
                w.js('Array.from(document.querySelectorAll("button")).find(b=>b.innerText.trim()==="返回素材库").click()')
                w.wait('!document.querySelector(".detail-media video")')
            w.quit_ui()


if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--stress',type=int,default=0,metavar='ROUNDS')
    args=parser.parse_args()
    if not args.stress:run(True)
    run(False,args.stress)
