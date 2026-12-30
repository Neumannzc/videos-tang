import {endOf,limit,ordered,transitionSpan,tween,type Film,type Grade,type Item,type Track} from './model'
import type {Painted} from './regions'

// Canvas2D for immediate preview. Precise paused frames use the native painter.
type Ctx=CanvasRenderingContext2D
export type Surface={image:CanvasImageSource;width:number;height:number}
export type Layer={item:Item;ms:number;weight:number}
export type Row={track:Track;items:Item[]}
export const visualRows=(f:Film):Row[]=>f.tracks.filter(t=>!t.hidden&&t.kind!=='audio')
  .map(t=>({track:t,items:ordered(f,t.id)}))
// A transition may still need an earlier clip's final frame, even after
// splitting the incoming clip or starting an export inside the transition.
export function transitionSource(items:Item[],index:number,ms:number){
  const i=items[index],begin=i.start-(i.introAt??0)
  if(ms-begin>=transitionSpan(i,'intro')||!['dissolve','wipe','slide','zoom'].includes(i.intro))return
  let prev=index-1
  while(prev>=0&&items[prev].start>=begin)prev--
  const prior=items[prev]
  if(prior&&prior.kind!=='text'&&endOf(prior)===begin)return prior
}
export function layers(rows:Row[],ms:number):Layer[]{
  const result:Layer[]=[]
  for(const row of rows){
    const items=row.items
    let lo=0,hi=items.length
    while(lo<hi){
      const j=Math.floor((lo+hi)/2)
      if(items[j].start<=ms)lo=j+1
      else hi=j
    }
    const i=items[lo-1]
    if(!i||ms>=endOf(i))continue
    const prior=transitionSource(items,lo-1,ms)
    if(prior)result.push({item:prior,ms:prior.length-.5,weight:1})
    result.push({item:i,ms:ms-i.start,weight:1})
  }
  return result
}
type Canvas=HTMLCanvasElement
export class PaintKit {
  private pool=new Map<string,Canvas>()
  constructor(private make:(w:number,h:number)=>Canvas){}
  surface(id:string,w:number,h:number){
    w=Math.max(1,Math.round(w));h=Math.max(1,Math.round(h))
    let canvas=this.pool.get(id)
    if(!canvas){canvas=this.make(w,h);this.pool.set(id,canvas)}
    if(canvas.width!==w||canvas.height!==h){canvas.width=w;canvas.height=h}
    const ctx=canvas.getContext('2d')!
    ctx.clearRect(0,0,w,h)
    return {canvas,ctx}
  }
  clear(){this.pool.clear()}
}
function colorize(ctx:Ctx,w:number,h:number,g:Grade){
  if(!g.warmth&&!g.shadows&&!g.highlights)return
  const frame=ctx.getImageData(0,0,w,h),d=frame.data
  const warm=g.warmth*.56
  for(let n=0;n<d.length;n+=4){
    const v=(d[n]*.213+d[n+1]*.715+d[n+2]*.072)/255
    const bias=(1-v)*(1-v)*g.shadows*.85+v*v*g.highlights*.85
    d[n]+=bias+warm;d[n+1]+=bias;d[n+2]+=bias-warm
  }
  ctx.putImageData(frame,0,0)
}
function media(i:Item,s:Surface,ctx:Ctx,w:number,h:number,kit:PaintKit):[number,number]{
  const crop=i.crop,g=i.grade,mask=i.mask
  const sx=s.width*crop.left/100,sy=s.height*crop.top/100
  const sw=s.width*(100-crop.left-crop.right)/100,sh=s.height*(100-crop.top-crop.bottom)/100
  const r=i.fit==='contain'?Math.min(w/sw,h/sh):Math.max(w/sw,h/sh)
  const dw=i.fit==='stretch'?w:sw*r,dh=i.fit==='stretch'?h:sh*r
  if(mask.type==='none'&&!g.light&&!g.contrast&&g.saturation===100&&!g.warmth&&!g.shadows&&!g.highlights&&!g.hue&&!g.blur){
    ctx.drawImage(s.image,sx,sy,sw,sh,-dw/2,-dh/2,dw,dh)
    return [dw,dh]
  }
  const factor=Math.min(1,Math.max(w,h)*1.25/Math.max(dw,dh))
  const a=Math.max(1,Math.round(dw*factor)),b=Math.max(1,Math.round(dh*factor))
  const {canvas,ctx:layer}=kit.surface('media',a,b)
  layer.save()
  const filters=[]
  if(g.light)filters.push('brightness('+(g.light+100)+'%)')
  if(g.contrast)filters.push('contrast('+(g.contrast+100)+'%)')
  if(g.saturation!==100)filters.push('saturate('+g.saturation+'%)')
  if(g.hue)filters.push('hue-rotate('+g.hue+'deg)')
  if(g.blur)filters.push('blur('+g.blur*b/1080+'px)')
  if(filters.length)layer.filter=filters.join(' ')
  layer.drawImage(s.image,sx,sy,sw,sh,0,0,a,b)
  layer.restore()
  colorize(layer,a,b,g)
  if(mask.type!=='none'){
    const {canvas:stencil,ctx:m}=kit.surface('stencil',a,b)
    const x=mask.cx*a/100,y=mask.cy*b/100,u=mask.w*a/200,v=mask.h*b/200
    m.save();m.beginPath()
    if(mask.type==='rect')m.rect(x-u,y-v,u*2,v*2)
    if(mask.type==='circle')m.ellipse(x,y,u,v,0,0,2*Math.PI)
    if(mask.type==='polygon'){
      mask.points.forEach(([px,py],n)=>n?m.lineTo(px*a/100,py*b/100):m.moveTo(px*a/100,py*b/100))
      m.closePath()
    }
    m.fillStyle='white'
    if(mask.soft>0)m.filter='blur('+Math.min(a,b)*mask.soft/200+'px)'
    m.fill();m.restore()
    layer.save()
    layer.globalCompositeOperation=mask.invert?'destination-out':'destination-in'
    layer.drawImage(stencil,0,0)
    layer.restore()
  }
  ctx.drawImage(canvas,-dw/2,-dh/2,dw,dh)
  return [dw,dh]
}
const fonts={
  sans:'"Noto Sans CJK SC", "WenQuanYi Micro Hei", "Noto Sans CJK JP", sans-serif',
  serif:'"Noto Serif CJK SC", "Noto Serif CJK JP", "WenQuanYi Micro Hei", serif',
  mono:'"DejaVu Sans Mono", "WenQuanYi Micro Hei", monospace',
  wen:'"WenQuanYi Micro Hei", "Noto Sans CJK SC", "Noto Sans CJK JP", sans-serif'
}
function text(i:Item,ctx:Ctx,w:number,h:number):[number,number]{
  const s=i.style
  const px=h*s.size/100,rows:string[]=[]
  ctx.font=(s.italic?'italic ':'')+(s.bold?'bold ':'')+px+'px '+fonts[s.font]
  ctx.textBaseline='middle'
  ctx.textAlign=s.align
  for(const line of i.text.split(/\r?\n/)){
    let part=''
    for(const char of line){
      if(part&&ctx.measureText(part+char).width>w*.92){rows.push(part);part=''}
      part+=char
    }
    rows.push(part)
  }
  const rw=Math.max(...rows.map(line=>ctx.measureText(line).width))
  if(s.box>0){
    ctx.save();ctx.globalAlpha*=s.box/100;ctx.fillStyle=s.background
    ctx.fillRect(-rw/2-px*.29,-rows.length*.64*px-px*.05,rw+.58*px,rows.length*1.28*px+px*.1)
    ctx.restore()
  }
  ctx.fillStyle=s.color;ctx.strokeStyle=s.edge;ctx.lineWidth=px*s.stroke/100;ctx.lineJoin='round'
  if(s.shadow){ctx.shadowColor='rgba(0,0,0,.7)';ctx.shadowOffsetY=.055*px;ctx.shadowBlur=px*.1}
  rows.forEach((line,n)=>{
    const y=(n-(rows.length-1)/2)*1.28*px,x=s.align==='center'?0:s.align==='left'?-rw/2:rw/2
    if(s.stroke>0)ctx.strokeText(line,x,y)
    ctx.fillText(line,x,y)
  })
  const pad=s.box>0 ? .58 : Math.max(.08,s.stroke/100)
  return [!i.text.trim()&&!s.box?0:rw+px*pad,px*(rows.length*1.28+.1)]
}
export function drawFrame(ctx:Ctx,w:number,h:number,background:string,items:Layer[],inputs:Map<string,Surface>,kit:PaintKit){
  const painted:Painted[]=[]
  ctx.save();ctx.fillStyle=background;ctx.fillRect(0,0,w,h)
  for(const layer of items){
    const {item:i,ms}=layer,s=inputs.get(i.id)
    if(i.kind!=='text'&&(!s||!s.width||!s.height))continue
    const p=tween(i,ms)
    ctx.save()
    const intro=limit((ms+(i.introAt??0))/transitionSpan(i,'intro'),0,1)
    const outro=limit((i.length-ms+(i.outroAt??0))/transitionSpan(i,'outro'),0,1)
    let alpha=p.opacity/100*layer.weight,shift=0,zoom=1,flash=0
    let left=0,right=1
    for(const [mode,t,dir] of [[i.intro,intro,1],[i.outro,outro,-1]] as const){
      if(t>=1||mode==='cut')continue
      if(mode==='fade'||mode==='dissolve')alpha*=t
      if(mode==='slide')shift+=dir*(1-t)*w
      if(mode==='zoom'){zoom*=.65+.35*t;alpha*=t}
      if(mode==='flash')flash=Math.max(flash,1-t)
      if(mode==='wipe'){
        if(dir===1)right=t;else left=1-t
        ctx.beginPath();ctx.rect(dir===1?0:w*(1-t),0,w*t,h);ctx.clip()
      }
    }
    ctx.globalAlpha=limit(alpha,0,1)
    if(i.backdrop&&s){
      ctx.save()
      const size=Math.max(w/s.width,h/s.height)*1.18
      ctx.filter='blur('+Math.max(3,h/28)+'px) brightness(70%)'
      ctx.drawImage(s.image,(w-size*s.width)/2,(h-size*s.height)/2,size*s.width,size*s.height)
      ctx.restore()
    }
    ctx.translate(w*(.5+p.x/100)+shift,h*(.5+p.y/100))
    ctx.rotate(p.angle*Math.PI/180)
    const scale=zoom*p.scale/100
    ctx.scale(i.flipX?-scale:scale,i.flipY?-scale:scale)
    const [dw,dh]=i.kind==='text'?text(i,ctx,w,h):media(i,s!,ctx,w,h,kit)
    if(flash>=1)painted.length=0
    else if(dw>0&&dh>0&&alpha>0&&right>left){
      const {a,b,c,d,e,f}=ctx.getTransform()
      painted.push({id:i.id,clip:[left,right],axes:[
        (e-(a*dw+c*dh)/2)/w,(f-(b*dw+d*dh)/2)/h,
        a*dw/w,b*dw/h,c*dh/w,d*dh/h
      ]})
    }
    ctx.restore()
    if(flash>0){ctx.save();ctx.globalAlpha=flash;ctx.fillStyle='white';ctx.fillRect(0,0,w,h);ctx.restore()}
  }
  ctx.restore()
  return painted
}
