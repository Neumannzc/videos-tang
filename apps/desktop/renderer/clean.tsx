import {useEffect,useRef,useState,type PointerEvent} from 'react'
import {Check,Pause,Play,Trash2,Volume2,VolumeX,X} from 'lucide-react'
import {clamp,clock,useWindowKeydown,cssPercent,desk,IconButton,Player,mediaUrl,type Asset,type Job,type Mode,type Rect} from './common'
import {modeName} from './library'
export const modes:Mode[]=['original','repair','crop']
const even=(x:number)=>Math.round(x/2)*2
type BoxInput={file:Asset;boxes:Rect[];set:(list:Rect[])=>void;index:number;select:(n:number)=>void}
function conflict(box:Rect,list:Rect[],self:number){
  const [x,y,w,h]=box
  return list.some(([a,b,c,d],i)=>i!==self&&x<a+c&&a<x+w&&y<b+d&&b<y+h)
}
export function Overlay({file,boxes,index,set,select}:BoxInput){
  const {toast}=desk()
  const [draft,show]=useState<{id:number;rect:Rect}>()
  const width=even(file.width),height=even(file.height)
  const start=(e:PointerEvent<HTMLDivElement>)=>{
    if(e.button!==0)return
    e.stopPropagation()
    const rect=e.currentTarget.getBoundingClientRect()
    const target=(e.target as HTMLElement).closest('[data-box]')
    const id=target?Number(target.getAttribute('data-box')):boxes.length
    if(id>=6)return toast('最多可设置 6 个清理区域。',true)
    const original=boxes[id]
    const resize=(e.target as HTMLElement).hasAttribute('data-resize')
    const point=(cx:number,cy:number)=>[clamp(even((cx-rect.left)*width/rect.width),0,width),clamp(even((cy-rect.top)*height/rect.height),0,height)]
    const [x,y]=point(e.clientX,e.clientY)
    let next:Rect|undefined
    if(original)select(id)
    const move=(ev:globalThis.PointerEvent)=>{
      const [px,py]=point(ev.clientX,ev.clientY)
      if(!original)next=[Math.min(px,x),Math.min(py,y),Math.abs(px-x),Math.abs(py-y)]
      else{
        const [a,b,w,h]=original
        next=resize?[a,b,clamp(w+px-x,4,width-a),clamp(h+py-y,4,height-b)]:
          [clamp(a+px-x,0,width-w),clamp(b+py-y,0,height-h),w,h]
      }
      show({id,rect:next})
    }
    const done=()=>{
      window.removeEventListener('pointermove',move);window.removeEventListener('pointerup',done);window.removeEventListener('blur',done)
      show(undefined)
      if(!next)return
      if(next[2]<4||next[3]<4)return toast('框选范围太小，请拖出一个矩形。',true)
      if(conflict(next,boxes,id))return toast('清理区域不能重叠。',true)
      const result=boxes.slice();result[id]=next;set(result);select(id)
    }
    window.addEventListener('pointermove',move);window.addEventListener('pointerup',done);window.addEventListener('blur',done)
  }
  const all=boxes.slice()
  if(draft)all[draft.id]=draft.rect
  return <div className="cleanup-overlay" onPointerDown={start} data-testid="overlay">
    {all.map(([x,y,w,h],i)=><div data-box={i} key={i} className={'cleanup-rect '+(i===index||draft?.id===i?'active ':'')+(conflict(all[i],all,i)?'conflict':'')}
      style={{left:cssPercent(x/width),top:cssPercent(y/height),width:cssPercent(w/width),height:cssPercent(h/height)}}>
      <span>{i+1}</span><i data-resize="true"/>
    </div>)}
  </div>
}
function Numeric({value,label,max,min,change}:{value:number;label:string;max:number;min:number;change:(v:number)=>void}){
  const [editing,set]=useState('')
  const [focus,active]=useState(false)
  return <label className="box-number">{label}<input type="number" aria-label={label} min={min} max={max} step="2" value={focus?editing:value}
    onFocus={e=>{set(String(value));e.target.select();active(true)}} onKeyDown={e=>{if(e.key==='Enter')e.currentTarget.blur()}}
    onChange={e=>set(e.target.value)} onBlur={()=>{active(false);if(editing.trim()&&Number.isFinite(Number(editing)))change(clamp(even(Number(editing)),min,max))}}/></label>
}
export function BoxPanel({file,boxes,index,set,select}:BoxInput){
  const {toast}=desk()
  const w=even(file.width),h=even(file.height)
  const box=boxes[index]
  const update=(i:number,n:number)=>{
    const next=[...box] as Rect
    next[i]=n
    if(conflict(next,boxes,index))return toast('当前清理区域与其他区域重叠。',true)
    set(boxes.map((r,i)=>i===index?next:r))
  }
  const preset=(right:boolean)=>{
    if(boxes.length>=6)return
    const bw=even(w*.17),bh=even(h*.1)
    const r:Rect=[right?w-bw:0,0,bw,bh]
    if(conflict(r,boxes,-1))return toast('选区有重叠，可直接移动已有选区。',true)
    set([...boxes,r]);select(boxes.length)
  }
  return <div className="box-panel">
    <div className="row wrap small-gap">
      <button className="btn small" disabled={boxes.length>=6} onClick={()=>preset(false)}>左上角</button>
      <button className="btn small" disabled={boxes.length>=6} onClick={()=>preset(true)}>右上角</button>
      <button className="link spacer" disabled={!boxes.length} onClick={()=>{set([]);select(0)}}>清空</button>
    </div>
    <div className="box-ids row small-gap">{boxes.map((_,i)=><button key={i} className={i===index?'active':''} onClick={()=>select(i)}>{i+1}</button>)}
      {box&&<IconButton css="spacer" title="删除当前选区" onClick={()=>{set(boxes.filter((_,i)=>i!==index));select(Math.max(0,index-1))}}><Trash2/></IconButton>}
    </div>
    {box&&<div className="box-values">
      {['X','Y','宽','高'].map((label,i)=><Numeric key={label+index} value={box[i]} label={label} max={[w-box[2],h-box[3],w-box[0],h-box[1]][i]} min={i>1?4:0} change={v=>update(i,v)}/>)}
    </div>}
  </div>
}
export function Compare({job,selected,choose,close}:{job:Job;selected:Mode;choose:(m:Mode)=>void;close:()=>void}){
  const videos=useRef<Array<HTMLVideoElement|null>>([])
  const attempt=useRef(0)
  const [at,time]=useState(0),[duration,total]=useState(0)
  const [playing,play]=useState(false),[muted,mute]=useState(true)
  const [mode,set]=useState(selected)
  const [error,warn]=useState(false)
  const {app,toast}=desk()
  const each=(f:(v:HTMLVideoElement)=>void)=>videos.current.forEach(v=>{if(v)f(v)})
  const pause=()=>{attempt.current++;each(v=>v.pause());play(false)}
  const jump=(ms:number)=>{each(v=>{v.currentTime=ms/1000});time(ms)}
  const toggle=async()=>{
    if(playing){pause();return}
    const request=++attempt.current
    if(at>=duration-60)jump(0)
    try{
      await Promise.all(videos.current.map(v=>v?.play()))
      if(request===attempt.current)play(true)
    }catch{
      if(request!==attempt.current)return
      pause();toast('无法同步播放，可等待预览就绪后重试。',true)
    }
  }
  useEffect(()=>{
    if(!playing)return
    const timer=window.setInterval(()=>{
      const [master,...others]=videos.current
      if(!master||master.paused){pause();return}
      time(Math.round(master.currentTime*1000))
      for(const other of others)if(other&&Math.abs(master.currentTime-other.currentTime)>.13)other.currentTime=master.currentTime
    },48)
    return ()=>clearInterval(timer)
  },[playing])
  useEffect(()=>{
    if(app!=='editor')pause()
    return ()=>{attempt.current++}
  },[app])
  useWindowKeydown(e=>{
    if(app!=='editor'||e.defaultPrevented||e.isComposing||document.querySelector('.desktop>.shade'))return
    if(e.key==='Escape'){e.preventDefault();close()}
    if(e.key===' '&&!(e.target instanceof Element&&e.target.closest('button,summary,input:not([type=range]),select,textarea,[contenteditable=true]'))){
      e.preventDefault();void toggle()
    }
  })
  return <div className="shade compare-shade">
    <div className="compare-dialog col" role="dialog" aria-label="版本对比">
      <header className="bar"><div><h2>选择处理版本</h2><p>同步检查选段，选择要保存的画面。</p></div><IconButton title="关闭对比" onClick={close}><X/></IconButton></header>
      <div className="compare-grid grow">
        {modes.map((m,i)=><button key={m} className={mode===m?'active':''} onClick={()=>set(m)}>
          <Player ref={el=>{videos.current[i]=el}} src={mediaUrl(job.variants![m]!)} preload="auto" playsInline muted={i!==0||muted}
            onLoadedMetadata={e=>{if(!i)total(Math.round(e.currentTarget.duration*1000))}} onError={()=>warn(true)}
            onEnded={()=>{if(!i){pause();jump(duration)}}}/>
          <span>{modeName[m]} {mode===m&&<Check/>}</span>
        </button>)}
      </div>
      {error&&<p className="negative">预览文件无法播放，请重新生成。</p>}
      <div className="compare-controls row">
        <IconButton title={playing?'暂停对比':'同步播放'} onClick={toggle}>{playing?<Pause/>:<Play/>}</IconButton>
        <span className="mono">{clock(at,true)}</span>
        <input type="range" className="grow" aria-label="预览进度" value={at} min={0} max={duration||1} onChange={e=>jump(Number(e.target.value))}/>
        <span className="mono">{clock(duration,true)}</span>
        <IconButton title="切换预览声音" onClick={()=>mute(!muted)}>{muted?<VolumeX/>:<Volume2/>}</IconButton>
      </div>
      <footer className="row end"><button className="btn" onClick={close}>继续调整</button><button className="btn primary" onClick={()=>choose(mode)}>采用{modeName[mode]}</button></footer>
    </div>
  </div>
}
