import {useCallback,useEffect,useEffectEvent,useLayoutEffect,useRef,useState,type MouseEvent,type PointerEvent,type ReactNode} from 'react'
import {ArrowDownToLine,Clapperboard,Film,Folders,Image as ImageIcon,Layers3,ListChecks,MessageCircle,
  Play,ScanSearch,Settings,Sparkles} from 'lucide-react'
import {api,clamp,desk,labels,useWindowKeydown,running,Spinner,type AppName} from './common'
import {dockDefaults,dockSizeRange,tools} from './desktop-options'
import {itemActions} from './item-actions'

export const icons={produce:Film,agent:Sparkles,library:ImageIcon,download:ArrowDownToLine,editor:Play,studio:Clapperboard,projects:Folders,analyze:ScanSearch,batch:Layers3,settings:Settings,tasks:ListChecks}
function Mark({name}:{name:AppName}){
  const Icon=icons[name]
  return <span aria-hidden="true" className={'mark '+name}>{name==='editor'?<img src="icon.png" alt=""/>:name==='agent'?<>
    <MessageCircle className="bubble" fill="white" strokeWidth={0}/><Sparkles className="stars" fill="currentColor" strokeWidth={1.5}/></>:
    name==='library'?<><i/><ImageIcon className="gallery" fill="#daefff" color="#0b73ed" strokeWidth={2.1}/></>:<Icon strokeWidth={name==='settings'?1.9:2.7}/>}</span>
}

type Folder='raw'|'clip'
export type DesktopItem=AppName|Folder
export type Popup={x:number;y:number;source:'desktop'|'dock';item?:DesktopItem}
export function popupAt(e:MouseEvent,source:Popup['source'],item?:DesktopItem):Popup{
  e.preventDefault()
  e.stopPropagation()
  const rect=e.currentTarget.getBoundingClientRect()
  return {source,item,x:e.clientX||rect.left+rect.width/2,y:e.clientY||rect.top+rect.height/2}
}

export function DesktopIcons({selected,select,showMenu}:{
  selected?:DesktopItem;select:(name?:DesktopItem)=>void;showMenu:(menu:Popup)=>void
}){
  const {desktop:{options},open,view}=desk()
  function icon(name:DesktopItem){
    const folder=name==='raw'||name==='clip'
    const title=folder?name==='raw'?'原始素材':'个人素材':labels[name]
    return <button key={name} data-shortcut={name} aria-label={'打开'+title} title={'双击打开'+title}
      {...itemActions('desktop',selected===name,()=>select(name),()=>folder?view(undefined,name):open(name),()=>select())}
      onContextMenu={e=>{select(name);showMenu(popupAt(e,'desktop',name))}}>
      {folder?<span className={'folder-art '+name}><span/></span>:<Mark name={name}/>}
      <span className="icon-label">{title}</span>
    </button>
  }
  return <>
    {options.shortcuts&&<nav aria-label="桌面快捷方式" className="desktop-apps">{tools.map(icon)}</nav>}
    <nav aria-label="素材文件夹" className="folders">{icon('raw')}{icon('clip')}</nav>
  </>
}

export function PopupMenu({at,children,dismiss,className='desktop-pop'}:{
  at?:Popup;children:ReactNode;dismiss:()=>void;className?:string
}){
  const ref=useRef<HTMLDivElement>(null)
  const {desktop:{options:{dockPosition}}}=desk()
  useLayoutEffect(()=>{
    const el=ref.current!
    el.querySelector<HTMLButtonElement>('button:enabled')?.focus({preventScroll:true})
    if(!at)return
    let {x,y}=at
    const dock=at.source==='dock'&&document.querySelector('.dock')?.getBoundingClientRect()
    if(dock){
      if(dockPosition==='bottom'){x-=el.offsetWidth/2;y=dock.top-el.offsetHeight-8}
      else{x=dockPosition==='left'?dock.right+8:dock.left-el.offsetWidth-8;y-=el.offsetHeight/2}
    }
    el.style.left=clamp(x,6,innerWidth-el.offsetWidth-6)+'px'
    el.style.top=clamp(y,6,innerHeight-el.offsetHeight-6)+'px'
  },[at,dockPosition])
  return <div className={'pop '+className} ref={ref} onContextMenu={e=>e.preventDefault()} onClick={dismiss}
    onKeyDown={e=>{
      if(e.key==='Tab'||e.code==='Tab'){dismiss();return}
      if(!['ArrowUp','ArrowDown','Home','End'].includes(e.key))return
      e.preventDefault()
      const buttons=[...e.currentTarget.querySelectorAll<HTMLButtonElement>('button:enabled')]
      const active=buttons.indexOf(document.activeElement as HTMLButtonElement)
      const index=e.key==='Home'?0:e.key==='End'?buttons.length-1:active+(e.key==='ArrowDown'?1:-1)
      buttons[(index+buttons.length)%buttons.length]?.focus()
    }}>{children}</div>
}

type Switch={order:AppName[];index:number}
export function WindowSwitcher({opened,blocked}:{opened:AppName[];blocked:boolean}){
  const {app,open}=desk()
  const [choice,show]=useState<Switch>()
  // A quick press can release Ctrl before React has painted the switcher.
  const current=useRef<Switch>(undefined)
  const cancel=useCallback(()=>{
    if(!current.current)return
    current.current=undefined
    show(undefined)
  },[])
  useLayoutEffect(()=>{if(blocked)cancel()},[blocked,cancel])
  useWindowKeydown(e=>{
    if(blocked||e.isComposing||e.altKey||e.defaultPrevented)return
    const list=current.current
    // WebKitGTK reports Shift+Tab as key "Unidentified", code "Tab".
    const tab=(e.ctrlKey||e.metaKey)&&(e.key==='Tab'||e.code==='Tab')
    if(!list&&(!tab||!opened.length||document.querySelector('.focused .shade,.focused [role=dialog]')))return
    if(!tab&&!['ArrowRight','ArrowLeft','Escape'].includes(e.key))return
    e.preventDefault()
    e.stopImmediatePropagation()
    if(e.key==='Escape')return cancel()
    const order=list?.order??[...opened].reverse()
    const step=e.key==='ArrowLeft'||(tab&&e.shiftKey)?-1:1
    const start=list?.index??(app?order.indexOf(app):step>0?-1:0)
    const index=(start+step+order.length)%order.length
    current.current={order,index}
    show(current.current)
  },true)
  const up=useEffectEvent((e:KeyboardEvent)=>{
    const list=current.current
    if(!list||!['Control','Meta'].includes(e.key))return
    cancel()
    const name=list.order[list.index]
    if(opened.includes(name))open(name)
  })
  useLayoutEffect(()=>{
    window.addEventListener('keyup',up,true)
    window.addEventListener('blur',cancel)
    window.addEventListener('pointerdown',cancel,true)
    return ()=>{
      window.removeEventListener('keyup',up,true)
      window.removeEventListener('blur',cancel)
      window.removeEventListener('pointerdown',cancel,true)
    }
  },[cancel])
  if(!choice)return null
  return <div className="window-switcher" role="status">
    {choice.order.map((name,index)=><div key={name} aria-current={index===choice.index}><Mark name={name}/>
      {labels[name]}</div>)}
  </div>
}

type Drag={name:AppName;over:number;offset:number}
export function Dock({opened,minimize,menu,showMenu,blocked}:{
  blocked:boolean
  opened:AppName[];minimize:(name:AppName)=>void;menu:boolean;showMenu:(popup:Popup)=>void
}){
  const {data,lib,open,app,desktop:{options,change,flush}}=desk()
  const {dockPosition:position,dockSize:size,dockAutoHide:auto,dockIndicators,dockOrder}=options
  const {min,max}=dockSizeRange
  const vertical=position!=='bottom'
  const downloads=lib?.jobs.filter(j=>j.kind==='download'&&running(j)).length||0
  const [drag,setDrag]=useState<Drag>()
  const [resizing,setResizing]=useState(false)
  const suppress=useRef(false)
  const [hover,setHover]=useState(false)
  const [edge,setEdge]=useState(false)
  const timer=useRef(0)
  useEffect(()=>{
    setEdge(false)
    if(!auto)return
    let delay=0
    const stop=api.listen(({event,data})=>{
      if(event!=='dock-edge')return
      clearTimeout(delay)
      if(data)setEdge(true)
      else delay=window.setTimeout(()=>setEdge(false),260)
    })
    return ()=>{stop();clearTimeout(delay)}
  },[auto,position])
  useEffect(()=>()=>clearTimeout(timer.current),[])
  const reveal=()=>{clearTimeout(timer.current);setHover(true)}
  const leave=()=>{
    clearTimeout(timer.current)
    timer.current=window.setTimeout(()=>setHover(false),260)
  }
  const order=dockOrder as AppName[]
  const start=(e:PointerEvent<HTMLElement>,name?:AppName)=>{
    if(e.button!==0||!data)return
    suppress.current=false
    const el=e.currentTarget
    const x=e.clientX,y=e.clientY
    const step=el.querySelector<HTMLElement>('.mark')?.offsetWidth||0
    let over=-1
    const move=(ev:globalThis.PointerEvent)=>{
      if(ev.pointerId!==e.pointerId)return
      const dx=ev.clientX-x,dy=ev.clientY-y
      if(!name){
        const delta=position==='bottom'?-dy:position==='left'?dx:-dx
        change({dockSize:clamp(Math.round(size+delta),min,max)},true)
        return
      }
      const offset=vertical?dy:dx
      if(over<0&&Math.abs(offset)<5)return
      suppress.current=true
      const index=order.indexOf(name)
      over=clamp(index+Math.round(offset/(step+9)),0,order.length-1)
      setDrag({name,over,offset})
    }
    const finish=(cancel=false)=>{
      el.removeEventListener('pointermove',move)
      el.removeEventListener('pointerup',up)
      el.removeEventListener('lostpointercapture',abort)
      window.removeEventListener('blur',abort)
      window.removeEventListener('keydown',key,true)
      if(el.hasPointerCapture(e.pointerId))el.releasePointerCapture(e.pointerId)
      if(!name){
        if(cancel)change({dockSize:size})
        else void flush()
        setResizing(false)
      }else if(!cancel&&over>=0&&over!==order.indexOf(name)){
        const reordered=order.filter(k=>k!==name)
        reordered.splice(over,0,name)
        change({dockOrder:reordered})
      }
      setDrag(undefined)
    }
    const up=(ev:globalThis.PointerEvent)=>{
      if(ev.pointerId!==e.pointerId)return
      move(ev)
      finish()
    }
    const abort=()=>finish(true)
    const key=(ev:KeyboardEvent)=>{if(ev.key==='Escape'){ev.stopImmediatePropagation();abort()}}
    if(!name)setResizing(true)
    el.setPointerCapture(e.pointerId)
    el.addEventListener('pointermove',move)
    el.addEventListener('pointerup',up)
    el.addEventListener('lostpointercapture',abort)
    window.addEventListener('blur',abort)
    window.addEventListener('keydown',key,true)
  }
  function entry(name:AppName,index?:number){
    const active=app===name,pin=index!==undefined,held=drag?.name===name
    const from=drag?order.indexOf(drag.name):-1
    let shift=''
    if(pin&&drag){
      if(held)shift=drag.offset+'px'
      else if(index>from&&index<=drag.over)shift='-100%'
      else if(index<from&&index>=drag.over)shift='100%'
    }
    return <button key={name} aria-label={labels[name]} aria-current={active?'true':undefined}
      data-app={name} disabled={!data||(!lib&&name!=='settings')}
      style={shift?{transform:(vertical?'translateY(':'translateX(')+shift+')'}:undefined}
      className={(active?'active ':'')+(held?'held':'')}
      onPointerDown={pin?e=>start(e,name):undefined}
      onClick={e=>{
        if(pin&&e.detail&&suppress.current){suppress.current=false;return}
        if(e.altKey&&active)minimize(name)
        else open(name)
      }}>
      <Mark name={name}/><span className="dock-label" aria-hidden="true">{labels[name]}</span>
      {dockIndicators&&opened.includes(name)&&<i className="running-dot"/>}
      {name==='download'&&downloads>0&&<b className="badge">{downloads}</b>}
      {name==='agent'&&data?.chat.busy&&<b className="badge"><Spinner/></b>}
    </button>
  }
  return <div inert={blocked} className={'dock-area '+(auto&&!edge&&!hover&&!menu&&!drag&&!resizing?'concealed':'')}
    onPointerEnter={reveal} onPointerLeave={leave} onContextMenu={e=>{
      if(data)showMenu(popupAt(e,'dock',(e.target as Element).closest<HTMLElement>('[data-app]')?.dataset.app as AppName|undefined))
    }}>
    {auto&&<div className="dock-edge" onPointerEnter={reveal}/>}
    <div className="dock-track">
      <nav className={'dock'+(drag||resizing||menu?' adjusting':'')} aria-label="应用程序">
        {order.map(entry)}
        {opened.includes('tasks')&&entry('tasks')}
        <div className="dock-divider" role="slider" aria-label="程序坞大小" tabIndex={0}
          aria-orientation={vertical?'horizontal':'vertical'} aria-valuemin={min} aria-valuemax={max} aria-valuenow={size}
          title="拖动调整大小，双击恢复默认大小" onPointerDown={e=>start(e)} onDoubleClick={()=>change({dockSize:dockDefaults.dockSize})}
          onKeyDown={e=>{
            if(!['ArrowUp','ArrowRight','ArrowDown','ArrowLeft','Home','End'].includes(e.key))return
            e.preventDefault()
            const n=e.key==='Home'?min:e.key==='End'?max:size+(['ArrowUp','ArrowRight'].includes(e.key)?2:-2)
            change({dockSize:clamp(n,min,max)})
          }}/>
        {entry('settings')}
      </nav>
    </div>
  </div>
}
