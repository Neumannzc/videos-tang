import {type Mask,type Item} from './model'

// Normalized origin, u and v vectors. Same payload for the native still and
// the Canvas2D playback path, ordered back to front.
export type Region={id:string;metrics?:[number,number,number];axes:[number,number,number,number,number,number];clip:[number,number]}
export type Painted=Region|{flash:true}
export type Hit={region:Region;item:Item;locked:boolean}

function inside(mask:Mask,u:number,v:number){
  const x=100*u,y=100*v
  if(mask.type==='none')return true
  let visible=false
  if(mask.type==='circle')visible=Math.hypot((x-mask.cx)*2/mask.w,(y-mask.cy)*2/mask.h)<=1
  if(mask.type==='rect')visible=Math.abs(x-mask.cx)*2<=mask.w&&Math.abs(y-mask.cy)*2<=mask.h
  if(mask.type==='polygon'){
    const p=mask.points
    for(let n=0,j=p.length-1;n<p.length;j=n++){
      const [a,b]=p[n],[c,d]=p[j]
      if((b>y)!==(d>y)&&x<a+(y-b)*(c-a)/(d-b))visible=!visible
    }
  }
  return mask.invert?!visible:visible
}
export function pickPoint(hits:Hit[],x:number,y:number){
  if(x<0||x>1||y<0||y>1)return
  for(let j=hits.length-1;j>=0;j--){
    const {region:{axes,clip},item,locked}=hits[j]
    if(x<clip[0]||x>clip[1])continue
    const [l,t,a,b,c,d]=axes,det=a*d-b*c
    if(!det)continue
    const u=((x-l)*d-(y-t)*c)/det,v=((y-t)*a-(x-l)*b)/det
    const inRect=u>=0&&u<=1&&v>=0&&v<=1
    if(inRect&&(item.kind==='text'||inside(item.mask,u,v)))return locked?undefined:item
    if(item.kind!=='text'&&item.backdrop)return
  }
}
export function outline({axes:[l,t,a,b,c,d],clip:[lo,hi]}:Region){
  let corners=[[l,t],[l+a,t+b],[l+a+c,t+b+d],[l+c,t+d]]
  // Intersect with animated wipes before drawing the overlay.
  for(const [edge,direction] of [[lo,1],[hi,-1]]){
    const next:number[][]=[]
    for(let j=0;j<corners.length;j++){
      const [x,y]=corners[j],[prev,py]=corners[(j+corners.length-1)%corners.length]
      const on=(x-edge)*direction>=0
      if(on!==((prev-edge)*direction>=0))next.push([edge,py+(y-py)*(edge-prev)/(x-prev)])
      if(on)next.push([x,y])
    }
    corners=next
  }
  return corners.map(p=>p.join(',')).join(' ')
}
