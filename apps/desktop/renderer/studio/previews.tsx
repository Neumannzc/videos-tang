import {useEffect,useLayoutEffect,useRef,useState} from 'react'
import {Layers,Play,X} from 'lucide-react'
import {call,desk,IconButton,Spinner} from '../common'
import {endOf,formatTime} from '../../../../packages/studio/model'
import {cutDesk} from './cut'
import {Tick} from './fields'

type Part={start:number;end:number;key:string;id:string;ready:boolean;hit:boolean}
export type Band=Part&{state:'ready'|'pending'|'dirty'|'rendering'|'failed'}
type Zone={start:number;end:number;film:string}
export const states={pending:'待渲染',dirty:'已变更',rendering:'正在渲染',ready:'已缓存',failed:'需重试'}
const stamp=(t:number)=>formatTime(t).replace(/^00:/,'')
const stop=()=>void call('studio.previews',{stop:true}).catch(()=>{})

// A content change invalidates the old bindings immediately. Debounce the
// inexpensive inventory; encoding is always a separate, explicit request.
export function PreviewPanel({resolution,proxy,choose,replay}:{
  resolution:number;proxy:boolean;choose:(on:boolean)=>void;replay:(parts:Band[])=>void
}){
  const {app,lib}=desk()
  const {film,ms,length,items,bands,setBands}=cutDesk()
  const [open,show]=useState(false)
  const [zone,setZone]=useState<Zone>()
  const [busy,wait]=useState(false)
  const [error,warn]=useState('')
  const node=useRef<HTMLDivElement>(null)
  const version=useRef(0)
  const active=useRef(false)
  const wanted=useRef(false)
  const before=useRef<Band[]>([])
  const pref='tang.preview.region.'+lib.id
  const current=zone?.film===film.id&&zone.start<length?zone:undefined
  const start=current?.start??0,end=Math.min(current?.end??0,length)
  const cancel=()=>{
    version.current++
    wanted.current=false
    if(active.current)stop()
    active.current=false
    wait(false)
    setBands(old=>old.map(v=>v.state==='rendering'?{...v,state:'pending'}:v))
  }
  // Restore this film's region before the first click can open the panel.
  // A passive reset can otherwise close it again after that click.
  useLayoutEffect(()=>{
    let last:Zone|undefined
    try{last=JSON.parse(localStorage.getItem(pref)||'null')}catch{}
    before.current=[];setBands([]);warn('');show(false);wanted.current=false
    setZone(last?.film===film.id&&Number.isSafeInteger(last.start)&&Number.isSafeInteger(last.end)&&last.end>last.start&&last.start>=0&&last.end-last.start<=120000?last:undefined)
  },[film.id,pref])
  useEffect(()=>{
    if(!open)return
    const close=(event:PointerEvent)=>{if(!node.current?.contains(event.target as Node))show(false)}
    window.addEventListener('pointerdown',close)
    return ()=>window.removeEventListener('pointerdown',close)
  },[open])
  useEffect(()=>{
    const token=++version.current
    const run=wanted.current
    wanted.current=false
    wait(false)
    setBands([])
    if(!current||app!=='studio')return
    wait(true)
    warn('')
    const update=async()=>{
      if(version.current!==token)return
      active.current=true
      const live=()=>version.current===token
      try{
        const list=await call<Part[]>('studio.previews',{op:'status',film,resolution,start,end})
        if(!live())return
        const snapshot:Band[]=list.map(row=>{
          const old=before.current.find(v=>v.start===row.start)
          const dirty=!!old&&(old.key!==row.key||old.ready||old.state==='dirty')
          return {...row,state:row.ready?'ready':dirty?'dirty':'pending'}
        })
        const replace=(i:number,part:Band)=>{
          snapshot[i]=part
          before.current=[...snapshot]
          setBands([...snapshot])
        }
        before.current=snapshot.slice()
        setBands(snapshot.slice())
        if(!run)return
        for(let n=0;n<snapshot.length;n++){
          const row=snapshot[n]
          if(row.ready)continue
          replace(n,{...row,state:'rendering'})
          try{
            const done=await call<Part>('studio.previews',{op:'render',film,resolution,start:row.start,end:row.end,key:row.key})
            if(!live())return
            replace(n,{...done,state:'ready'})
          }catch(e){
            if(live())replace(n,{...row,state:'failed'})
            throw e
          }
        }
      }catch(e){
        if(live())warn((e as Error).message)
      }finally{if(live()){active.current=false;wait(false)}}
    }
    const timer=setTimeout(()=>void update(),run?35:230)
    return ()=>{
      ++version.current;clearTimeout(timer)
      if(active.current)stop()
      active.current=false
    }
  },[zone,app,film,resolution,start,end])
  const prepare=(at:number,to:number,render=true)=>{
    const next={film:film.id,start:at,end:Math.min(at+120000,to,length)}
    try{localStorage.setItem(pref,JSON.stringify(next))}catch{}
    wanted.current=render
    setZone(next)
  }
  const dismiss=()=>{
    cancel();setZone(undefined);setBands([]);before.current=[]
    try{localStorage.removeItem(pref)}catch{}
  }
  const ready=bands.filter(x=>x.ready).length
  const from=ms>=length?0:ms
  const play=(n:number)=>{
    const sequence:Band[]=[]
    for(const b of bands.slice(n)){if(!b.ready)break;sequence.push(b)}
    if(sequence.length){show(false);replay(sequence)}
  }
  return <div ref={node} className="zone-tools">
    <IconButton title="后台预览" active={open} onClick={()=>show(!open)}>{busy?<Spinner/>:<Layers/>}</IconButton>
    {open&&<div className="zone-pop stack" role="region" aria-label="后台预览">
      <div className="bar"><h4>后台预览</h4><IconButton title="收起后台预览" onClick={()=>show(false)}><X/></IconButton></div>
      <Tick label="流畅模式自动准备 960 像素代理" value={proxy} set={choose}/>
      <small>流畅模式优先显示可对帧的代理，暂停后用原片复核。合成和导出使用原片。后台每 5 秒准备一段，单次最多 2 分钟。</small>
      <div className="row wrap small-gap">
        <button className="btn small" disabled={busy||!length} onClick={()=>prepare(from,from+30000)}>从此处 30 秒</button>
        <button className="btn small" disabled={busy||!items.length}
          onClick={()=>prepare(Math.min(...items.map(i=>i.start)),Math.max(...items.map(endOf)))}>准备所选片段</button>
        <button className="btn small" disabled={busy||!length} onClick={()=>prepare(0,length)}>{length<=120000?'准备全片':'准备前 2 分钟'}</button>
      </div>
      {current&&<>
        <div className="bar wrap"><small>{stamp(start)} – {stamp(end)}</small><b>{ready} / {bands.length} 段可用</b></div>
        <div className="zone-grid">{bands.map((r,n)=><button key={r.key} className={'band '+r.state} disabled={!r.ready}
          title={stamp(r.start)+' – '+stamp(r.end)+' · '+states[r.state]} onClick={()=>play(n)}>{n+1}</button>)}</div>
        <div className="row small-gap wrap">{(['ready','pending','dirty','rendering'] as const).map(k=><small key={k}><i className={'band '+k}/>{states[k]}</small>)}</div>
        <div className="row small-gap wrap">
          {busy?<button className="btn small" onClick={cancel}>取消后台预览</button>:
            <button className="btn small" onClick={()=>prepare(start,end)}>更新预览</button>}
          <button className="btn tinted small" disabled={!bands[0]?.ready} onClick={()=>play(0)}><Play/>分段回放</button>
          <button className="link" disabled={busy} onClick={dismiss}>隐藏区间</button>
        </div>
        <small>点已缓存的段号可从该段连续试听。段间切换可能短暂停顿，修改后点“更新预览”只补缺失区间。</small>
      </>}
      {error&&<small className="negative">{error}</small>}
    </div>}
  </div>
}
