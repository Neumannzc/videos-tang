import {useEffect,useMemo,useRef,useState,type PointerEvent} from 'react'
import {ChevronLeft,ChevronRight,Focus,ZoomIn,ZoomOut} from 'lucide-react'
import {call,clamp,clock,cssPercent,desk,IconButton,parseClock,pic,type Asset} from './common'

export function TimeField({label,value,jump,commit}:{label:string;value:number;jump:()=>void;commit:(ms:number)=>void}){
  const [raw,set]=useState<string>()
  const {toast}=desk()
  return <span className="time-field">
    <button onClick={jump} title={'跳至'+label}>{label}</button>
    <input aria-label={label} value={raw??clock(value,true)} onChange={e=>set(e.target.value)}
      onFocus={e=>e.target.select()} onKeyDown={e=>{
        if(e.key==='Enter')e.currentTarget.blur()
        if(e.key==='Escape'){const input=e.currentTarget;set(undefined);requestAnimationFrame(()=>input.blur())}
      }} onBlur={()=>{
        if(raw===undefined)return
        const ms=parseClock(raw);set(undefined)
        if(!Number.isFinite(ms))toast('请输入秒数或时分秒，例如 00:00:03.500',true)
        else commit(ms)
      }}/>
  </span>
}
interface Props{
  file:Asset;at:number;start:number;end:number;seek:(v:number)=>void;select:(start:number,end:number,playhead:number)=>void
}
function Waves({points}:{points:number[]}){
  const d=useMemo(()=>points.map((v,i)=>{
    // Give quiet passages room on the 44 px track without changing the audio.
    const h=Math.max(.65,Math.sqrt(v/128)*20.8)
    return 'M'+(i+.5)+' '+(22-h).toFixed(1)+'v'+(2*h).toFixed(1)
  }).join(''),[points])
  return <svg className="waveform" role="img" aria-label="音频波形" viewBox={'0 0 '+(points.length||1)+' 44'} preserveAspectRatio="none">
    <path d={d} fill="none" stroke="currentColor" strokeWidth=".78"/></svg>
}
export function Timeline({file,at,start,end,seek,select}:Props){
  const max=Math.min(180000,file.duration),min=Math.min(1000,max)
  const initial=Math.min(45000,max)
  const [span,setSpan]=useState(initial)
  const [offset,setOffset]=useState(clamp(start-initial*.18,0,file.duration-initial))
  const [points,setPoints]=useState<number[]>([])
  const [error,setError]=useState('')
  const [width,setWidth]=useState(900)
  const [hover,setHover]=useState<number>()
  const track=useRef<HTMLDivElement>(null)
  const moving=useRef(false)
  const last=useRef(at)
  const from=Math.round(offset)
  useEffect(()=>{
    const observer=new ResizeObserver(([r])=>setWidth(r.contentRect.width))
    observer.observe(track.current!)
    return ()=>observer.disconnect()
  },[])
  useEffect(()=>{
    if(at!==last.current&&!moving.current&&(at<from||at>from+span))setOffset(clamp(at-span*.15,0,file.duration-span))
    last.current=at
  },[at])
  useEffect(()=>{
    setPoints([]);setError('')
    if(!file.audio)return
    let current=true
    const debounce=window.setTimeout(async()=>{
      try{
        const samples=await call<number[]>('wave',{id:file.id,start:from,span})
        if(current)setPoints(samples)
      }catch(e){if(current)setError((e as Error).message)}
    },150)
    return ()=>{current=false;clearTimeout(debounce)}
  },[file.id,from,span])
  const pos=(ms:number)=>cssPercent((ms-from)/span)
  function pan(v:number){setOffset(Math.round(clamp(v,0,file.duration-span)))}
  function zoom(factor:number,pivot=clamp(at,from,from+span)){
    const next=clamp(Math.round(span*factor),min,max)
    setOffset(Math.round(clamp(pivot-(pivot-from)*next/span,0,file.duration-next)))
    setSpan(next)
  }
  function fit(){
    const next=clamp(Math.round((end-start)*1.3),min,max)
    setOffset(Math.round(clamp(start-(next-(end-start))/2,0,file.duration-next)))
    setSpan(next)
  }
  const toTime=(client:number)=>{
    const rect=track.current!.getBoundingClientRect()
    return Math.round(from+span*clamp((client-rect.left)/rect.width,0,1))
  }
  const drag=(e:PointerEvent)=>{
    if(e.button!==0)return
    const what=(e.target as HTMLElement).closest('[data-grip]')?.getAttribute('data-grip')||'seek'
    const first=toTime(e.clientX),x=e.clientX
    let moved=false
    moving.current=true
    function move(ev:globalThis.PointerEvent){
      const t=toTime(ev.clientX)
      if(Math.abs(ev.clientX-x)>2)moved=true
      setHover(undefined)
      if(what==='start')select(clamp(t,0,end-1),end,clamp(t,0,end-1))
      else if(what==='end')select(start,clamp(t,start+1,file.duration),clamp(t,start+1,file.duration))
      else if(what==='region'){
        const delta=clamp(t-first,-start,file.duration-end)
        select(start+delta,end+delta,start+delta)
      }else seek(t)
    }
    function done(){
      if(!moved&&what!=='seek')seek(what==='start'?start:what==='end'?end:first)
      moving.current=false
      window.removeEventListener('pointermove',move);window.removeEventListener('pointerup',done);window.removeEventListener('blur',done)
    }
    if(what==='seek')seek(first)
    window.addEventListener('pointermove',move);window.addEventListener('pointerup',done);window.addEventListener('blur',done)
  }
  const step=[100,200,250,500,1000,2000,3000,5000,10000,15000,30000,60000].find(n=>n>=span/Math.max(1,Math.floor(width/96)))||60000
  const ticks=[]
  for(let t=Math.ceil(from/step)*step;t<=from+span;t+=step)ticks.push(t)
  const thumbs=clamp(Math.round(width/96),5,18)
  const shift=(n:number)=>pan(from+n*span*.65)
  return <div className="timeline">
    <div className="timeline-tools bar">
      <div className="row small-gap">
        <strong>时间轴</strong>
        <span className="vline"/>
        <TimeField label="入点" value={start} jump={()=>seek(start)} commit={n=>select(n,end,n)}/>
        <TimeField label="出点" value={end} jump={()=>seek(end)} commit={n=>select(start,n,n)}/>
        <span className="edit-length">选段 <b>{clock(end-start,true)}</b></span>
      </div>
      <div className="row small-gap zoom-tools">
        <IconButton title="适配选段" onClick={fit}><Focus/></IconButton>
        <IconButton title="缩小时间轴" disabled={span>=max} onClick={()=>zoom(1.65)}><ZoomOut/></IconButton>
        <input type="range" aria-label="时间轴缩放" min={0} max={100} disabled={max===min} value={max===min?0:Math.round(100*Math.log(max/span)/Math.log(max/min))} onChange={e=>{
          const target=max*(min/max)**(Number(e.target.value)/100);zoom(target/span)
        }}/>
        <IconButton title="放大时间轴" disabled={span<=min} onClick={()=>zoom(1/1.65)}><ZoomIn/></IconButton>
      </div>
    </div>
    <div className="track" data-testid="track" ref={track} onPointerDown={drag} onPointerMove={e=>{if(!moving.current)setHover(toTime(e.clientX))}} onPointerLeave={()=>setHover(undefined)}
      onWheel={e=>{
        const delta=e.deltaY||e.deltaX
        if(e.ctrlKey||e.metaKey||span===max&&span===file.duration)zoom(delta>0?1.18:1/1.18,toTime(e.clientX))
        else pan(from+delta*span/800)
      }}>
      <div className="ruler" style={{backgroundSize:cssPercent(step/(span*5))+' 5px',backgroundPositionX:pos(0)}}>
        {ticks.map(n=><div key={n} style={{left:pos(n)}}><span>{step>=1000?clock(n):clock(n,true).slice(3,-1)}</span></div>)}
      </div>
      <div className="reel">{Array.from({length:thumbs},(_,i)=>(
        <div key={i}><img loading="eager" src={pic(file.id,from+(i+.5)*span/thumbs)}/></div>))}</div>
      <div className="sound">{points.length?<Waves points={points}/>:<span>{!file.audio?'无音轨':error||'读取波形…'}</span>}</div>
      <div className="outside" style={{left:0,width:cssPercent(clamp((start-from)/span,0,1))}}/>
      <div className="outside" style={{right:0,width:cssPercent(clamp((from+span-end)/span,0,1))}}/>
      {end>=from&&start<=from+span&&<div data-grip="region" className="selection" style={{left:pos(start),width:cssPercent((end-start)/span)}}>
        <button aria-label="拖动入点" data-grip="start"/><button aria-label="拖动出点" data-grip="end"/>
      </div>}
      {hover!==undefined&&!moving.current&&<div className="hover-time" style={{left:pos(hover)}}><span>{clock(hover,true)}</span></div>}
      <div className="playhead" style={{left:pos(at)}}/>
    </div>
    <div className="pan-strip">
      <button title="向前滚动" onClick={()=>shift(-1)} disabled={!from}><ChevronLeft/></button>
      <div className="pan-area" onPointerDown={e=>{
        const rect=e.currentTarget.getBoundingClientRect()
        const update=(x:number)=>pan((x-rect.left)/rect.width*file.duration-span/2)
        update(e.clientX);e.currentTarget.setPointerCapture(e.pointerId)
      }} onPointerMove={e=>{
        if(e.currentTarget.hasPointerCapture(e.pointerId)){const b=e.currentTarget.getBoundingClientRect();pan((e.clientX-b.left)/b.width*file.duration-span/2)}
      }}>
        <div style={{left:cssPercent(from/file.duration),width:cssPercent(span/file.duration)}}/>
      </div>
      <button title="向后滚动" onClick={()=>shift(1)} disabled={from+span>=file.duration}><ChevronRight/></button>
    </div>
  </div>
}
