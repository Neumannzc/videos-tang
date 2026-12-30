import {useLayoutEffect,useRef,useState} from 'react'
import {desk,pic} from '../common'
import {drawFrame,layers,PaintKit,type Row,type Surface} from '../../../../packages/studio/composite'
import {formatTime,sourceTime} from '../../../../packages/studio/model'
import {cutDesk} from './cut'

// A separate surface keeps a hover (and every late image callback) away
// from the authoritative canvas, its hit regions, and the edit cursor.
export function HoverFrame({rows,blocked}:{rows:Row[];blocked:boolean}){
  const {film,hover,asset,playing,ms,view}=cutDesk()
  const {app}=desk()
  const image=useRef<HTMLCanvasElement>(null)
  const [stamp,show]=useState<number>()
  const ratio=Math.min(1,480/Math.max(film.width,film.height))
  const w=Math.round(film.width*ratio),h=Math.round(film.height*ratio)
  useLayoutEffect(()=>{
    show(undefined)
    if(blocked||app!=='studio'||playing||view==='cinema')return
    const kit=new PaintKit((width,height)=>Object.assign(document.createElement('canvas'),{width,height}))
    let sequence=0,timer=0,last:number|undefined
    const display=async(at:number,ticket:number)=>{
      const list=layers(rows,at),frames=new Map<string,Surface>()
      try{
        await Promise.all(list.map(async({item:i,ms:dt})=>{
          const a=asset(i.asset)
          if(!a||a.sha!==i.sha||a.missing||a.trashed||a.hashMismatch)return
          const img=new Image()
          // Reuse the thumbnail cache. This surface is always labelled as a preview.
          img.src=pic(a.id,i.kind==='image'?0:Math.floor(sourceTime(i,dt)/100)*100)
          await img.decode()
          frames.set(i.id,{image:img,width:img.naturalWidth,height:img.naturalHeight})
        }))
        if(sequence!==ticket||!image.current)return
        drawFrame(image.current.getContext('2d',{alpha:false})!,w,h,film.background,list,frames,kit)
        show(at)
      }catch{if(sequence===ticket)show(undefined)}
    }
    const point=(at?:number)=>{
      if(last===at)return
      last=at
      const ticket=++sequence
      clearTimeout(timer)
      show(undefined)
      if(at!==undefined)timer=window.setTimeout(()=>void display(at,ticket),55)
    }
    hover.current=point
    return ()=>{sequence++;clearTimeout(timer);kit.clear();hover.current=null}
  },[app,playing,ms,view,film,blocked,rows])
  return <div className="hover-frame" hidden={stamp===undefined} data-hover-time={stamp}>
    <canvas ref={image} width={w} height={h}/>
    <span>悬停预览 · {formatTime(stamp??0)}</span>
  </div>
}
