import {useEffect,useLayoutEffect,useMemo,useRef,useState,type PointerEvent as Hand} from 'react'
import {api,call,desk,type EditPoint} from '../common'
import {atFrame,formatTime,limit,total,type Film} from '../../../../packages/studio/model'
import {overviewPins,pinLabels,type Pin} from '../../../../packages/studio/overview'
import type {Detail,Summary} from '../../../../packages/workflow/model'
import {cutDesk} from './cut'

const swatches={mark:'#ffca63',agent:'#c0a8ff',replace:'#6decdf',caption:'#ffb262',issue:'#ff7980'}
const levels={issue:0,caption:1,replace:2,agent:3,mark:4}

// Query only the expanded project. Invalidate before showing a new revision.
export function useReview(film:string,revision:number,production?:string){
  const [detail,set]=useState<Detail>()
  const [label,notice]=useState('')
  const {app}=desk()
  useEffect(()=>{
    set(undefined);notice('')
    if(!revision||!['studio','projects'].includes(app))return
    let stop=false,ticket=0,timer=0
    const refresh=async()=>{
      const id=++ticket
      try{
        const key=production||(await call<Summary[]>('video.list_productions',{film,limit:1}))[0]?.id
        if(stop||id!==ticket)return
        const p=key?await call<Detail>('video.production_status',{id:key}):undefined
        if(stop||id!==ticket)return
        const current=p&&p.film===film&&p.currentRevision===revision&&p.revision===revision
        set(current?p:undefined)
        notice(p&&!current?'审片待刷新':p?.session&&!p.decisions.some(d=>d.agentSelection)?'Agent 任务 · 无区间':'')
      }catch{if(!stop&&id===ticket){set(undefined);notice('审片信息暂不可用')}}
    }
    void refresh()
    const off=api.listen(({event,data})=>{
      if(event!=='films'&&(event!=='production'||production&&data.id!==production))return
      ticket++;set(undefined);clearTimeout(timer)
      timer=window.setTimeout(refresh,120)
    })
    return ()=>{stop=true;clearTimeout(timer);off()}
  },[film,revision,production,app])
  return {detail:detail&&detail.film===film&&detail.revision===revision?detail:undefined,label}
}

export function MiniTimeline({film:f,head,selected,pins,viewport,jump,drag}:{
  film:Film;head?:number;selected?:string[];pins:Pin[];viewport?:[number,number]
  jump:(at:number,pin?:Pin)=>void;drag?:(at:number)=>void
}){
  const length=useMemo(()=>Math.max(1,total(f)),[f])
  const canvas=useRef<HTMLCanvasElement>(null)
  const gesture=useRef<{x:number;moved:boolean;id:number}|undefined>(undefined)
  useLayoutEffect(()=>{
    const el=canvas.current!
    const draw=()=>{
      const dpi=window.devicePixelRatio||1
      const width=el.width=Math.round(el.clientWidth*dpi),height=el.height=Math.round(el.clientHeight*dpi)
      if(!width||!height)return
      const context=el.getContext('2d')!,px=width/length
      const set=new Set(selected)
      const tracks=new Map(f.tracks.map((t,k)=>[t.id,k]))
      const lane=height/(f.tracks.length||1)
      for(const i of f.items){
        const row=tracks.get(i.track)??0
        context.fillStyle=set.has(i.id)?'#ebffff':i.kind==='text'?'#a47a46':i.kind==='audio'?'#2e8075':'#426d93'
        context.fillRect(i.start*px,row*lane,Math.max(1,i.length*px-.5),Math.max(1,lane-dpi))
        if(set.has(i.id)){
          context.fillStyle='#cafef9'
          context.fillRect(i.start*px,0,Math.max(2*dpi,i.length*px),height)
        }
      }
      for(const p of pins){
        context.fillStyle=swatches[p.kind]
        const lane=height/5
        context.fillRect(p.at*px,levels[p.kind]*lane,Math.max(3*dpi,(p.end-p.at)*px),Math.max(2,lane))
        context.fillRect(p.at*px,0,dpi,height)
      }
    }
    const watch=new ResizeObserver(draw)
    watch.observe(el);draw()
    return ()=>watch.disconnect()
  },[f,length,selected,pins])
  const location=(e:Hand)=>{
    const rect=canvas.current!.getBoundingClientRect()
    const raw=limit((e.clientX-rect.left)/rect.width,0,1)*length
    const at=Math.min(length,atFrame(raw,f.fps))
    const y=(e.clientY-rect.top)*5/rect.height
    const pin=pins.find(p=>Math.floor(y)===levels[p.kind]&&raw>=p.at&&raw<=p.end)||
      pins.filter(p=>Math.abs(p.at-raw)*rect.width/length<=5).sort((a,b)=>Math.abs(levels[a.kind]+.5-y)-Math.abs(levels[b.kind]+.5-y))[0]
    return {at,pin}
  }
  const percent=(ms:number)=>limit(ms/length*100,0,100)+'%'
  return <div className="mini-timeline">
    <canvas ref={canvas} aria-label="全片总览定位" onPointerDown={e=>{
      if(e.button!==0||!e.isPrimary)return
      e.currentTarget.setPointerCapture(e.pointerId)
      gesture.current={x:e.clientX,moved:false,id:e.pointerId}
    }} onPointerMove={e=>{
      const g=gesture.current
      const {at,pin}=location(e)
      e.currentTarget.title=pin?pinLabels[pin.kind]+' · '+formatTime(pin.at)+' '+pin.label:formatTime(at)
      if(g&&g.id===e.pointerId&&Math.abs(e.clientX-g.x)>3)g.moved=true
      if(g?.moved)drag?.(at)
    }} onPointerUp={e=>{
      const g=gesture.current
      if(!g||g.id!==e.pointerId)return
      gesture.current=undefined
      const {at,pin}=location(e)
      if(!g.moved)jump(pin?.at??at,pin)
      else drag?.(at)
    }} onLostPointerCapture={()=>{gesture.current=undefined}}/>
    {viewport&&<i style={{left:percent(viewport[0]),width:percent(Math.min(length-viewport[0],viewport[1]))}}/>}
    {head!==undefined&&<b style={{left:percent(head)}}/>}
  </div>
}

export function editPoint(film:string,revision:number,at:number,pin?:Pin,p?:Detail):EditPoint{
  return {film,revision,at,item:pin?.item,clip:pin?.clip,asset:pin?.asset,
    production:pin&&pin.kind!=='mark'&&p?.state==='review'?p.id:undefined}
}

export function Overview({viewport}:{viewport:[number,number]}){
  const {film,savedRevision:rev,origin,goTo,sel,ms,seek,locate}=cutDesk()
  const {detail,label}=useReview(film.id,rev,origin?.production)
  const pins=useMemo(()=>overviewPins(film,rev,detail),[film,rev,detail])
  const position=(at:number)=>{seek(at);locate(undefined,at)}
  const jump=(at:number,pin?:Pin)=>{
    if(pin&&pin.kind!=='mark'&&rev)goTo(editPoint(film.id,rev,at,pin,detail))
    else position(at)
  }
  return <div className="overview row">
    <select aria-label="总览标记" title={label||'按标记定位，拖动总览可自由定位'} value="" onChange={e=>{
      const p=pins[+e.target.value]
      if(p)jump(p.at,p)
    }}>
      <option value="" disabled>{label||'全片 · '+pins.length+' 标记'}</option>
      {pins.map((p,i)=><option key={i} value={i}>{pinLabels[p.kind]} · {formatTime(p.at)} · {p.label}</option>)}
    </select>
    <MiniTimeline film={film} head={ms} selected={sel} viewport={viewport} pins={pins} jump={jump} drag={position}/>
  </div>
}
