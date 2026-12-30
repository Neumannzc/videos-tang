import {useEffect,useRef,useState} from 'react'
import {ArrowLeft,Pause,Play,Plus} from 'lucide-react'
import {api,desk,IconButton,mediaUrl,Player,type Asset} from '../common'
import {checkedRange,formatTime,limit} from '../../../../packages/studio/model'
import {cutDesk} from './cut'
import {TimeField} from './fields'

export function SourceSelection({a,back,append}:{a:Asset;back:()=>void;append:()=>void}){
  const {ranges,setRanges,rangeKey,play,playing,view}=cutDesk()
  const {app}=desk()
  const saved=checkedRange(a,ranges[a.id])
  const {from,to}=saved??{from:0,to:a.duration}
  const [at,position]=useState(from),[live,listen]=useState(false),[failed,error]=useState(false)
  const [still,setStill]=useState<number>()
  const element=useRef<HTMLVideoElement>(null)
  const bound=(v:number)=>limit(Math.round(v),0,a.duration)
  const seek=(value:number)=>{
    element.current?.pause()
    listen(false);position(bound(value))
  }
  const edge=(side:'from'|'to',value:number)=>{
    const v=side==='from'?limit(bound(value),0,to-1):limit(bound(value),from+1,a.duration)
    setRanges(all=>({...all,[a.id]:{sha:a.sha,from,to,[side]:v}}))
    seek(v)
  }
  const clear=()=>{setRanges(all=>({...all,[a.id]:undefined}));seek(0)}
  useEffect(()=>{
    rangeKey.current=side=>edge(side,live&&element.current?element.current.currentTime*1000:at)
    return ()=>{rangeKey.current=null}
  })
  useEffect(()=>{
    if(app!=='studio'||view!=='full'||playing)element.current?.pause()
  },[app,view,playing])
  useEffect(()=>{
    if(live||!a.width)return
    const timer=setTimeout(()=>setStill(Math.min(at,a.duration-1)),60)
    return ()=>clearTimeout(timer)
  },[at,live])
  // WebKit can fire playing before seeked, with the old frame still visible.
  const reveal=(v:HTMLVideoElement)=>{
    if(!v.paused&&!v.seeking)setStill(undefined)
  }
  const toggle=()=>{
    const v=element.current!
    if(live){v.pause();return}
    play(false)
    v.currentTime=(at>=a.duration?from:at)/1000
    void v.play().catch(e=>{if(e.name!=='AbortError')error(true)})
  }
  return <div className="source-range grow scroll" data-range={a.id}>
    <div className="row small-gap"><IconButton title="返回素材列表" onClick={back}><ArrowLeft/></IconButton>
      <strong className="ellipsis">{a.title}</strong></div>
    <div className={'source-frame '+(!a.width?'audio':'')}>
      <Player key={a.sha} playsInline preload="metadata" ref={element} src={mediaUrl(a.id)}
        onTimeUpdate={e=>{if(!e.currentTarget.paused)position(bound(e.currentTarget.currentTime*1000))}}
        onPlaying={e=>{listen(true);reveal(e.currentTarget)}} onSeeked={e=>reveal(e.currentTarget)}
        onPause={e=>{if(live)position(bound(e.currentTarget.currentTime*1000));listen(false)}}
        onError={()=>error(true)}/>
      {!!a.width&&still!==undefined&&<img alt="素材定位画面" src={api.url!('frame',a.id,still)}/>}
    </div>
    <div className="row small-gap">
      <IconButton title={live?'暂停素材':'播放素材'} disabled={failed} onClick={toggle}>{live?<Pause/>:<Play/>}</IconButton>
      <TimeField label="定位" value={at} set={seek}/>
    </div>
    {failed&&<small>当前编码不能试听，可继续按时间选段。</small>}
    <input aria-label="素材定位滑块" type="range" min="0" max={a.duration} value={at} onChange={e=>seek(+e.target.value)}/>
    <div className="source-handles">
      <i style={{left:100*from/a.duration+'%',right:100-100*to/a.duration+'%'}}/>
      {(['from','to'] as const).map((side,n)=><input key={side} type="range" min="0" max={a.duration}
        value={n?to:from} aria-label={n?'出点手柄':'入点手柄'} onChange={e=>edge(side,+e.target.value)}/>)}
    </div>
    {(['from','to'] as const).map((side,n)=><div key={side} className="row small-gap">
      <button className="btn small" title={n?'设为出点 O':'设为入点 I'} onClick={()=>rangeKey.current?.(side)}>{n?'O':'I'}</button>
      <TimeField label={n?'出点':'入点'} value={n?to:from} set={v=>edge(side,v)}/>
    </div>)}
    <div className="bar"><small>长 {formatTime(to-from)}</small><button className="link" disabled={!saved} onClick={clear}>清除选段</button></div>
    <button className="btn primary small" onClick={()=>{element.current?.pause();append()}}><Plus/>{saved?'添加选段':'添加全部'}</button>
    <small>选段保留到切换工程。包含入点，不含出点。</small>
  </div>
}
