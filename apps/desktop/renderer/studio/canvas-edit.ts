import {useLayoutEffect,useRef,type PointerEvent as Hand,type MouseEvent as Click} from 'react'
import {endOf,limit,putKey,round,trackOf,tween,type Film,type Item} from '../../../../packages/studio/model'
import {outline,pickPoint,type Hit,type Painted} from '../../../../packages/studio/regions'
import {cutDesk} from './cut'
import {desk} from '../common'

type ImageFrame={film:Film;at:number;hits:Hit[]}

export function useCanvasEdit(at:number,redraw:React.RefObject<()=>void>,disabled:boolean){
  const {app}=desk()
  const {film,current,locked,pick,changeContent,playing,play,tool,cancelGesture,locate}=cutDesk()
  const display=useRef<HTMLCanvasElement>(null)
  const box=useRef<SVGSVGElement>(null)
  const frame=useRef<ImageFrame|undefined>(undefined)
  const draft=useRef<Item|undefined>(undefined)
  const selected=useRef<string|undefined>(undefined)
  const update=()=>{
    const el=box.current
    if(!el)return
    const hit=frame.current?.hits.find(v=>v.item.id===selected.current&&!v.locked)
    const points=hit?outline(hit.region):''
    // An unchanged SVG still invalidates the whole monitor on WebKitGTK.
    if(el.firstElementChild?.getAttribute('points')===points)return
    for(const line of Array.from(el.children))line.setAttribute('points',points)
  }
  const painted=(regions:Painted[],items:Item[])=>{
    const hits:Hit[]=[]
    for(const region of regions){
      if('flash' in region){hits.length=0;continue}
      const item=items.find(i=>i.id===region.id)
      if(item)hits.push({item,region,locked:trackOf(film,item).locked})
    }
    frame.current={film,at,hits}
    update()
  }
  useLayoutEffect(()=>{
    selected.current=disabled?undefined:current?.id
    if(!playing&&(frame.current?.film!==film||frame.current?.at!==at))frame.current=undefined
    update()
    return ()=>{cancelGesture.current?.()}
  },[film,at,current?.id,app,playing,disabled])

  const hitAt=(e:Hand|Click)=>{
    const r=display.current!.getBoundingClientRect(),v=frame.current
    if(!v||v.film!==film||(!playing&&v.at!==at))return
    return pickPoint(v.hits,(e.clientX-r.left)/r.width,(e.clientY-r.top)/r.height)
  }
  const screen=(e:Click)=>{
    if(e.target!==display.current||disabled||!frame.current)return
    const item=hitAt(e)
    play(false)
    pick(item)
    if(item){
      if(item.kind==='text')tool('字幕')
      locate(item.id)
    }
  }
  const drag=(e:Hand)=>{
    if(playing||disabled||!current||locked||current.kind==='audio'||at<current.start||at>=endOf(current)||e.button!==0)return
    if(hitAt(e)?.id!==current.id)return
    cancelGesture.current?.()
    const canvas=display.current!,rect=canvas.getBoundingClientRect(),x=e.clientX,y=e.clientY,dt=at-current.start
    const old=tween(current,dt),original=frame.current
    const coords=(ev:PointerEvent)=>({
      x:round(limit(old.x+(ev.clientX-x)/rect.width*100,-300,300)),
      y:round(limit(old.y+(ev.clientY-y)/rect.height*100,-300,300))
    })
    const set=(i:Item,pos:{x:number;y:number})=>{
      if(i.keys.length)putKey(i,dt,pos)
      else Object.assign(i,pos)
    }
    let copy:HTMLCanvasElement|undefined
    const move=(ev:PointerEvent)=>{
      if(ev.pointerId!==e.pointerId)return
      if(!copy){
        if(Math.hypot(ev.clientX-x,ev.clientY-y)<2)return
        copy=document.createElement('canvas')
        copy.width=canvas.width;copy.height=canvas.height
        copy.getContext('2d')!.drawImage(canvas,0,0)
      }
      const position=coords(ev)
      const temp={...current}
      set(temp,position)
      draft.current=temp
      // Even before video streams are ready, the selection follows the pointer.
      if(original){
        const region=original.hits.find(v=>v.item.id===current.id)?.region
        if(region){
          const axes:typeof region.axes=[...region.axes]
          axes[0]+=(position.x-old.x)/100;axes[1]+=(position.y-old.y)/100
          box.current?.setAttribute('points',outline({...region,axes}))
        }
      }
      redraw.current()
    }
    const stop=()=>{
      draft.current=undefined;cancelGesture.current=null
      window.removeEventListener('pointermove',move)
      window.removeEventListener('pointerup',release)
      window.removeEventListener('pointercancel',abort)
      window.removeEventListener('blur',abort)
      window.removeEventListener('keydown',escape)
    }
    const abort=()=>{
      stop()
      if(copy){
        canvas.getContext('2d')!.drawImage(copy,0,0)
        frame.current=original;update()
      }
    }
    const escape=(ev:KeyboardEvent)=>{if(ev.key==='Escape')abort()}
    const release=(ev:PointerEvent)=>{
      if(ev.pointerId!==e.pointerId)return
      const pos=coords(ev)
      if((!copy&&Math.hypot(ev.clientX-x,ev.clientY-y)<2)||(pos.x===old.x&&pos.y===old.y))return abort()
      stop()
      // One release = one history entry, even for successive drags <650 ms apart.
      if(!changeContent(i=>set(i,pos)))abort()
    }
    cancelGesture.current=abort
    window.addEventListener('pointermove',move)
    window.addEventListener('pointerup',release)
    window.addEventListener('pointercancel',abort)
    window.addEventListener('blur',abort)
    window.addEventListener('keydown',escape)
  }
  return {display,box,drag,screen,painted,draft}
}
