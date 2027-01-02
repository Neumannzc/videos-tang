import {useEffect,useLayoutEffect,useRef,useState,type PointerEvent,type ReactNode} from 'react'
import {Maximize2,Minimize2,Minus,X} from 'lucide-react'
import {clamp,desk,labels,type AppName} from './common'
import {icons} from './desktop'

export type WindowState={name:AppName;min:boolean;max:boolean;x:number;y:number;w:number;h:number}
const preset:Record<AppName,[number,number]>={produce:[1270,826],library:[1210,806],agent:[987,745],download:[902,708],settings:[934,714],editor:[1280,812],studio:[1400,920],projects:[1100,750],analyze:[1240,830],batch:[1090,750],tasks:[822,680]}
const minWidth=(name:AppName)=>['editor','studio'].includes(name)?850:700
const minHeight=470

function fit(frame:WindowState,cw:number,ch:number){
  const width=clamp(frame.w,Math.min(cw,minWidth(frame.name)),cw),height=clamp(frame.h,Math.min(ch,minHeight),ch)
  return {...frame,w:width,h:height,x:clamp(frame.x,0,cw-width),y:clamp(frame.y,0,ch-height)}
}
export function newFrame(name:AppName,count:number,area:HTMLElement){
  const aw=area.clientWidth,ah=area.clientHeight
  const w=Math.min(preset[name][0],aw-(aw<980?18:174)),h=Math.min(preset[name][1],ah-(ah<590?14:50))
  const shift=20*(count%3)
  return fit({name,x:Math.floor((aw-w)/2-(aw>980?29:0)+shift),y:Math.floor((ah-h)/2+shift/2),
    w,h,max:['editor','studio','produce'].includes(name)||aw<930||ah<485,min:false},aw,ah)
}

export function DesktopFrame({state,bounds,active,update,focus,close,children}:{
  state:WindowState;bounds:{width:number;height:number};active:boolean;update:(s:Partial<WindowState>)=>void
  focus:()=>void;close:()=>void;children:ReactNode
}){
  const ref=useRef<HTMLElement>(null)
  const [preview,setPreview]=useState<Partial<WindowState>>()
  const {desktop:{options}}=desk()
  // Keep the restore rectangle intact when changing the screen or Dock size.
  const {width:cw,height:ch}=bounds
  const {name,min,max,x,y,w,h}=fit({...state,...preview},cw,ch)
  const maximize=()=>update({max:!max})
  useLayoutEffect(()=>{
    const el=ref.current
    if(active&&el&&!el.contains(document.activeElement))el.focus({preventScroll:true})
  },[active])
  useEffect(()=>{
    if(min)ref.current?.querySelectorAll<HTMLMediaElement>('video,audio').forEach(v=>v.pause())
  },[min])
  const start=(e:PointerEvent,edge='')=>{
    if(max||e.button!==0||(e.target as HTMLElement).closest('button'))return
    const handle=e.currentTarget,sx=e.clientX,sy=e.clientY
    const rect=(ev:globalThis.PointerEvent)=>{
      const dx=ev.clientX-sx,dy=ev.clientY-sy
      if(!edge)return {x:clamp(x+dx,0,cw-w),y:clamp(y+dy,0,ch-h)}
      const mw=Math.min(cw,minWidth(name)),mh=Math.min(ch,minHeight)
      const left=edge.includes('w')?clamp(x+dx,0,x+w-mw):x
      const right=edge.includes('e')?clamp(x+w+dx,x+mw,cw):x+w
      const top=edge.includes('n')?clamp(y+dy,0,y+h-mh):y
      const bottom=edge.includes('s')?clamp(y+h+dy,y+mh,ch):y+h
      return {x:left,y:top,w:right-left,h:bottom-top}
    }
    // Only the frame being dragged needs to render between press and release.
    const move=(ev:globalThis.PointerEvent)=>{if(ev.pointerId===e.pointerId)setPreview(rect(ev))}
    const up=(ev:globalThis.PointerEvent)=>{
      if(ev.pointerId!==e.pointerId)return
      if(ev.clientX!==sx||ev.clientY!==sy)update(rect(ev))
      end()
    }
    const end=()=>{
      setPreview(undefined)
      handle.removeEventListener('lostpointercapture',end)
      window.removeEventListener('pointermove',move)
      window.removeEventListener('pointerup',up)
      window.removeEventListener('pointercancel',end)
      window.removeEventListener('blur',end)
    }
    handle.setPointerCapture(e.pointerId)
    handle.addEventListener('lostpointercapture',end)
    window.addEventListener('pointermove',move)
    window.addEventListener('pointerup',up)
    window.addEventListener('pointercancel',end)
    window.addEventListener('blur',end)
  }
  const Icon=icons[name]
  return <article ref={ref} tabIndex={-1} className={'frame '+name+'-frame '+(active?'focused ':'')+(max?'maximized':'')}
    onPointerDownCapture={()=>{if(!active)focus()}} style={max?undefined:{width:w,height:h,top:y,left:x}} hidden={min} aria-label={labels[name]}>
    <header className="traffic" onPointerDown={e=>start(e)} onDoubleClick={e=>{
      if((e.target as HTMLElement).closest('button'))return
      if(options.titleBarAction==='fill')maximize()
      if(options.titleBarAction==='minimize')update({min:true})
    }}>
      <div className="lights">
        <button title="关闭窗口" onClick={close}><X/></button><button title="最小化窗口" onClick={()=>update({min:true})}><Minus/></button>
        <button title={max?'还原窗口':'最大化窗口'} onClick={maximize}>{max?<Minimize2/>:<Maximize2/>}</button>
      </div>
      <strong><Icon/>{labels[name]}</strong>
      <div className="trailing">{name==='editor'?'棠剪':name==='agent'?'视频助手':''}</div>
    </header>
    <div className="frame-content">{children}</div>
    {!max&&['se','s','e','n','w','ne','sw','nw'].map(edge=>
      <i key={edge} className={'resize-edge '+edge} onPointerDown={e=>start(e,edge)}/>)}
  </article>
}
