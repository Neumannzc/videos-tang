import {useEffect,useRef,useState} from 'react'
import {Maximize,Minimize,Pause,Play,StepBack,StepForward,Volume2,VolumeX} from 'lucide-react'
import {api,clock,IconButton,mediaUrl,Player,type Asset} from './common'
import {usePreview} from './preview'

// For integral timebase ticks and constant-rate streams the absolute
// frame number is exact. Round upward once to get inside its display
// interval. Other streams ask the isolated decoder for adjacent PTS.
function adjacent(a:Asset,at:number,direction:1|-1){
  const [num,den]=(a.frameRate||'').split('/').map(Number)
  const [unit,ticks]=(a.timeBase||'').split('/').map(Number)
  if(a.variable!==false||a.frameOrigin||!a.frames||![num,den,unit,ticks].every(n=>Number.isSafeInteger(n)&&n>0)||
    !Number.isInteger((ticks*den)/(unit*num)))return
  const mul=BigInt(num),div=1000n*BigInt(den)
  const index=Math.min(a.frames-1,Number(BigInt(at)*mul/div))
  const next=Math.min(a.frames-1,Math.max(0,index+direction))
  return Number((BigInt(next)*div+mul-1n)/mul)
}

// While paused, decode by presentation time. A WebKit seek may display the
// previous sample on variable-rate streams even after firing "seeked".
export function SourcePlayer({asset,fallback}:{asset:Asset;fallback:()=>void}){
  const root=useRef<HTMLDivElement>(null),video=useRef<HTMLVideoElement>(null)
  const [at,position]=useState(0),[playing,setPlaying]=useState(false),[volume,setVolume]=useState(1)
  const [rate,setRate]=useState(1),[full,setFull]=useState(false),[muted,mute]=useState(false)
  const pending=useRef<number|undefined>(undefined)
  const [still,setStill]=useState<number|undefined>(0)
  const [error,failed]=useState(false)
  const preview=usePreview(fallback)
  const end=Math.max(1,asset.duration)
  const serial=useRef(0),queue=useRef(Promise.resolve())
  const [stepError,warn]=useState('')
  useEffect(()=>()=>{serial.current++},[])
  const seek=(ms:number,stepping=false)=>{
    if(!stepping)serial.current++
    warn('')
    const v=video.current!
    ms=Math.max(0,Math.min(end,Math.round(ms)))
    position(ms)
    const cue=preview.cue(v)
    if(cue){cue.time=ms/1000;cue.positioned=false;return}
    if(!v.paused){v.currentTime=ms/1000;return}
    pending.current=ms
    setStill(Math.min(end-1,ms))
  }
  const step=(direction:1|-1)=>{
    const el=video.current!
    if(preview.cue(el)||!el.paused){
      const time=preview.pause(el)
      seek(time*1000)
      setPlaying(false)
    }
    const ticket=serial.current
    queue.current=queue.current.then(async()=>{
      if(ticket!==serial.current||!video.current)return
      const ms=Math.min(end-1,pending.current??at)
      const next=adjacent(asset,ms,direction)??await api.call<number>('source.step',{id:asset.id,at:ms,direction})
      if(ticket===serial.current&&video.current)seek(Math.min(end-1,next),true)
    }).catch(e=>{if(ticket===serial.current)warn((e as Error).message)})
  }
  const toggle=()=>{
    serial.current++
    const el=video.current!
    if(preview.cue(el)){
      const time=preview.pause(el)
      setPlaying(false)
      seek(time*1000)
      return
    }
    if(!el.paused){preview.pause(el);return}
    const start=pending.current??at
    const next=start>=end?0:start/1000
    pending.current=undefined
    preview.start(el,next)
    setPlaying(true)
  }
  const changeRate=(value:number)=>{
    preview.speed(video.current!,value)
    setRate(value)
  }
  const levels=useRef({muted:false,volume:1})
  const syncLevels=()=>{
    const el=video.current
    if(!el)return
    const value=levels.current
    const gain=value.muted?0:value.volume
    if(el.volume!==gain)el.volume=gain
    if(el.muted!==value.muted)el.muted=value.muted
  }
  const changeMute=(value:boolean)=>{
    const el=video.current!
    levels.current.muted=value
    el.defaultMuted=value
    syncLevels()
    mute(value)
  }
  const toggleScreen=()=>{
    const screen=root.current!
    if(document.fullscreenElement===screen)void document.exitFullscreen().catch(()=>{})
    else void screen.requestFullscreen().catch(()=>{})
  }
  useEffect(()=>{
    const changed=()=>setFull(document.fullscreenElement===root.current)
    document.addEventListener('fullscreenchange',changed)
    return ()=>document.removeEventListener('fullscreenchange',changed)
  },[])
  if(error)return <Player playsInline controls preload="metadata" src={mediaUrl(asset.id)} onError={fallback}/>
  return <div className="source-player" ref={root} tabIndex={0} onKeyDown={e=>{
    if(e.target!==e.currentTarget)return
    if(e.code==='Space'){e.preventDefault();toggle()}
    if(e.key==='ArrowLeft'||e.key==='ArrowRight'){
      e.preventDefault()
      step(e.key==='ArrowRight'?1:-1)
    }
  }}>
    <div className="source-frame" onClick={()=>{root.current?.focus();toggle()}} onDoubleClick={toggleScreen}>
      <Player ref={video} playsInline preload="none" src={mediaUrl(asset.id)} onError={fallback}
        onCanPlay={e=>preview.ready(e.currentTarget)} onSeeked={e=>preview.ready(e.currentTarget)}
        onLoadedMetadata={syncLevels} onPlay={syncLevels} onPlaying={e=>{
          if(e.currentTarget.paused)return
          syncLevels();setStill(undefined);setPlaying(true)
        }}
        onTimeUpdate={e=>{
          const el=e.currentTarget
          if(!el.paused){
            position(Math.round(el.currentTime*1000))
          }
        }}
        onEnded={()=>{position(end);setStill(undefined);setPlaying(false)}}
        onPause={e=>{
          if(pending.current!==undefined||e.currentTarget.ended||!e.currentTarget.paused||preview.cue(e.currentTarget))return
          const ms=Math.round(e.currentTarget.currentTime*1000)
          position(ms);setStill(Math.min(end-1,ms));setPlaying(false)
        }}
        onVolumeChange={syncLevels} onRateChange={syncLevels}
        />
      {still!==undefined&&<img src={api.url!('frame',asset.id,still)} draggable={false} alt={asset.title} onError={()=>failed(true)}/>}
    </div>
    <div className="source-controls">
      {stepError&&<small role="alert">{stepError}</small>}
      <input className="source-position" aria-label="原片进度" type="range" value={at} min="0" max={end} step={1} onChange={e=>seek(+e.target.value)}/>
      <div className="row small-gap">
        <IconButton title={playing?'暂停原片':'播放原片'} onClick={toggle}>{playing?<Pause/>:<Play/>}</IconButton>
        <IconButton title="上一帧（←）" onClick={()=>step(-1)}><StepBack/></IconButton>
        <IconButton title="下一帧（→）" onClick={()=>step(1)}><StepForward/></IconButton>
        <span className="source-time">{clock(at,true)} <small>/ {clock(end,true)}</small></span>
        <div className="grow"/>
        <select aria-label="原片播放速度" value={rate} onChange={e=>changeRate(+e.target.value)}>
          {[.5,.75,1,1.25,1.5,2].map(n=><option key={n} value={n}>{n}×</option>)}
        </select>
        <IconButton title={muted?'恢复原声':'原片静音'} onClick={()=>changeMute(!muted)}>{muted?<VolumeX/>:<Volume2/>}</IconButton>
        <input aria-label="原片音量" className="source-volume" type="range" min="0" max="1" step=".01" value={muted?0:volume}
          onChange={e=>{levels.current.volume=+e.target.value;setVolume(+e.target.value);changeMute(false)}}/>
        <IconButton title={full?'退出全屏':'全屏预览'} onClick={toggleScreen}>{full?<Minimize/>:<Maximize/>}</IconButton>
      </div>
    </div>
  </div>
}
