// Serializable editing decisions, shared by the editor, Agent and exporter.
// All times are integer milliseconds on the composition timeline. A rate ramp
// is integrated over that interval to find the corresponding source time.
import {isPicture} from '../core/formats'
import type {Asset} from '../core/types'

export type TrackKind='video'|'audio'|'text'
export type MediaKind=TrackKind|'image'
export type Fit='contain'|'cover'|'stretch'
export const ids=()=>globalThis.crypto.randomUUID().replaceAll('-','')
export const limit=(n:number,lo:number,hi:number)=>Math.max(lo,Math.min(hi,n))
export const round=(n:number)=>Math.round(n*10000)/10000
export {isPicture} from '../core/formats'
export type Tween={x:number;y:number;scale:number;angle:number;opacity:number;gain:number}
export type Key=Tween&{at:number;ease:'linear'|'smooth'|'hold';curve?:[number,number]}
export type Crop={left:number;top:number;right:number;bottom:number}
export type Grade={light:number;contrast:number;saturation:number;warmth:number;hue:number;shadows:number;highlights:number;blur:number}
export type Point=[number,number]
export type Mask={type:'none'|'rect'|'circle'|'polygon';cx:number;cy:number;w:number;h:number;soft:number;invert:boolean;points:Point[]}
export type Style={size:number;font:'sans'|'serif'|'mono'|'wen';color:string;edge:string;stroke:number;background:string;box:number;
  bold:boolean;italic:boolean;align:'left'|'center'|'right';shadow:boolean}
export type Transition='cut'|'fade'|'dissolve'|'slide'|'wipe'|'zoom'|'flash'
export type Item=Tween&{
  textRole?:'subtitle'|'title'|'text'
  id:string;track:string;kind:MediaKind;asset?:string;sha?:string;name:string;start:number;length:number;offset:number;
  speed:number;endSpeed:number;reverse:boolean;freeze:boolean;silent:boolean;duck:boolean;fadeIn:number;fadeOut:number;
  fadeInAt?:number;fadeOutAt?:number;introAt?:number;outroAt?:number;
  fit:Fit;flipX:boolean;flipY:boolean;backdrop:boolean;crop:Crop;grade:Grade;mask:Mask;
  keys:Key[];intro:Transition;introMs:number;outro:Transition;outroMs:number;text:string;style:Style;group?:string
}
export type Track={id:string;transitionFor?:string;name:string;kind:TrackKind;locked:boolean;hidden:boolean;muted:boolean;gain:number}
export type Film={schema:1;transcriptBase?:string;id:string;name:string;revision:number;updated:number;created:number;width:number;height:number;
  fps:number;background:string;tracks:Track[];items:Item[];markers:{at:number;name:string}[];note:string}
export type FilmCard=Pick<Film,'id'|'name'|'revision'|'updated'|'width'|'height'|'fps'|'note'>&{
  duration:number;items:number;sources:string[];archived?:boolean;damaged?:boolean}
export type RenderSettings={width:number;height:number;fps:number;codec:'h264'|'hevc'|'aac'|'wav'|'mp3';bitrate:number;
  audioBitrate:number;device:'cpu'|'auto'|'nvenc';start:number;end:number;name:string;alpha?:boolean;reuse?:boolean}
export type Cue={start:number;end:number;text:string}
export type Shot={id?:string;quality?:number;light?:number;sharpness?:number;motion?:number;start:number;end:number;tags:string[];label:string;hash:string;dark:boolean;blur:boolean;score?:number;vector?:number[]}
export type Insight={asset:string;sha:string;at:number;shots:Shot[];subtitles:Cue[];category:string;tags:string[];vision:boolean;voice:boolean}
export type AnalysisCard=Omit<Insight,'shots'|'subtitles'>&{clips:number;captions:number}
export type Hit=Omit<Shot,'vector'>&{asset:string;title:string;score:number;duplicate?:boolean;semantic?:number;
  exact?:'caption'|'tag'|'asset';orientation?:'landscape'|'portrait'|'square'|'audio';used?:boolean}
export type BatchSpec={force?:boolean;quickCut?:boolean;action:'video'|'audio'|'cover'|'organize'|'shots'|'analyze';ids:string[];category:string;pattern:string;
  start:number;duration:number;width:number;height:number;fit:Fit;mute:boolean;codec:RenderSettings['codec'];device:RenderSettings['device'];
  fps:number;bitrate:number;crop:Crop;voice:boolean;vision:boolean;threshold:number;maxShots:number;skipPoor:boolean;selection?:{id:string;start:number;end:number}[]}
export const defaultsBatch=():BatchSpec=>({action:'video',ids:[],category:'批量处理',pattern:'{名称} · {序号}',start:0,duration:0,
  width:0,height:0,fit:'contain',mute:false,codec:'h264',device:'auto',fps:0,bitrate:0,crop:blankCrop(),voice:false,vision:false,threshold:30,maxShots:20,skipPoor:true})
export const blankCrop=():Crop=>({top:0,left:0,right:0,bottom:0})
export const flat=():Grade=>({light:0,contrast:0,saturation:100,warmth:0,hue:0,shadows:0,highlights:0,blur:0})
export const defaultText=():Style=>({size:5,font:'sans',color:'#ffffff',edge:'#111827',stroke:5,background:'#07101f',box:0,
  bold:true,italic:false,align:'center',shadow:true})
export const pose=(v:Tween):Tween=>({x:v.x,y:v.y,angle:v.angle,scale:v.scale,opacity:v.opacity,gain:v.gain})
export const homePose=():Tween=>({x:0,y:0,angle:0,scale:100,opacity:100,gain:100})
export const newTrack=(kind:TrackKind,name:string):Track=>({id:ids(),name,kind,hidden:false,locked:false,muted:false,gain:100})
export function project(name:string,width=1920,height=1080,fps=30):Film{
  return {schema:1,id:ids(),name,revision:0,created:Date.now(),updated:Date.now(),width,height,fps,background:'#000000',
    tracks:[newTrack('video','主视频'),newTrack('video','叠加画面'),newTrack('text','字幕'),newTrack('audio','旁白'),newTrack('audio','配乐')],
    items:[],markers:[],note:''}
}
export const endOf=(i:Item)=>i.start+i.length
export const total=(film:Film)=>film.items.reduce((a,v)=>Math.max(a,endOf(v)),0)
// A cue can start between output frames. The nearest earlier still would
// show a different cue, so use the first grid point actually in this clip.
export function reviewTime(i:Pick<Item,'start'|'length'>,at:number,fps:number){
  if(at<i.start||at>=i.start+i.length)return at
  const shown=Math.floor((at+.500001)*fps/1000)*1000/fps
  if(shown>=i.start)return at
  const first=Math.ceil(i.start*fps/1000-1e-7)*1000/fps
  return first<i.start+i.length&&Math.round(first)<i.start+i.length?Math.round(first):at
}
export const frameMS=(fps:number)=>1000/fps
export const atFrame=(ms:number,fps:number)=>Math.round(Math.round(ms*fps/1000)*1000/fps)
export const lane=(i:Item)=>i.kind==='image'?'video':i.kind
export const kindOf=(asset:Asset):MediaKind=>isPicture(asset.file)?'image':asset.width?'video':'audio'
export const trackOf=(f:Film,i:Item)=>f.tracks.find(t=>t.id===i.track)!
export const ordered=(f:Film,id:string)=>f.items.filter(i=>i.track===id).sort((a,b)=>a.start-b.start)
export const usable=(i:Item)=>i.kind==='video'||i.kind==='audio'
export const endSlot=(f:Film,track:string)=>f.items.reduce((n,i)=>i.track===track?Math.max(n,endOf(i)):n,0)
export const canPlace=(f:Film,track:string,start:number,length:number,omit:string[]=[])=>
  start>=0&&!f.items.some(i=>i.track===track&&!omit.includes(i.id)&&i.start<start+length&&endOf(i)>start)
export function ensureTrack(f:Film,kind:TrackKind,start:number,length:number,hint?:string){
  let t=f.tracks.find(v=>v.id===hint&&v.kind===kind&&!v.locked&&canPlace(f,v.id,start,length))
  t??=f.tracks.find(v=>v.kind===kind&&!v.locked&&canPlace(f,v.id,start,length))
  if(!t){
    if(f.tracks.length>=32)throw Error('没有可用轨道，请先清理轨道。')
    t=newTrack(kind,({video:'视频',audio:'声音',text:'文字'})[kind]+' '+(f.tracks.filter(v=>v.kind===kind).length+1))
    f.tracks.push(t)
  }
  return t
}
export function newItem(track:string,start:number,length:number,a?:Asset):Item{
  return {id:ids(),track,kind:a?kindOf(a):'text',asset:a?.id,sha:a?.sha,name:a?.title||'文字',start:Math.round(start),length:Math.max(1,Math.round(length)),
    offset:0,speed:1,endSpeed:1,reverse:false,freeze:false,silent:false,duck:false,fadeIn:0,fadeOut:0,fit:'contain',flipX:false,flipY:false,
    backdrop:false,crop:blankCrop(),mask:{type:'none',cx:50,cy:50,w:60,h:60,invert:false,soft:0,points:[[10,10],[90,10],[90,90],[10,90]]},
    grade:flat(),keys:[],...homePose(),intro:'cut',introMs:450,outro:'cut',outroMs:450,text:'',style:defaultText()}
}
// Temporary in/out points live in the editor session, never on the asset.
export type SourceRange={sha:string;from:number;to:number}
export function checkedRange(a:Asset,r?:SourceRange){
  if(r?.sha===a.sha&&Number.isSafeInteger(r.from)&&Number.isSafeInteger(r.to)&&
    r.from>=0&&r.from<r.to&&r.to<=a.duration&&!isPicture(a.file))return r
}
export function addFromBin(f:Film,a:Asset,range?:SourceRange,at?:number,hint?:string,sound=false){
  const r=checkedRange(a,range)
  const length=r?r.to-r.from:undefined
  if(sound&&a.width)return addAudio(f,a,at??0,hint,r?.from,length)
  return addMedia(f,a,at,hint,r?.from,length)
}
export function addMedia(f:Film,a:Asset,at?:number,hint?:string,offset=0,length?:number){
  const i=newItem('',0,length??(isPicture(a.file)?4000:a.duration-offset),a)
  i.offset=offset
  const t=f.tracks.find(v=>v.id===hint&&v.kind===lane(i)&&!v.locked)??f.tracks.find(v=>v.kind===lane(i)&&!v.locked)
  i.start=Math.round(at??(t?endSlot(f,t.id):0))
  i.track=ensureTrack(f,lane(i),i.start,i.length,t?.id).id
  f.items.push(i)
  return i
}
export function addAudio(f:Film,a:Asset,at:number,hint?:string,offset=0,length=a.duration-offset){
  if(!a.audio)throw Error('素材没有声音。')
  const i=newItem(ensureTrack(f,'audio',at,length,hint).id,at,length,a)
  i.kind='audio';i.offset=offset
  f.items.push(i)
  return i
}
export const textRole=(i:Item)=>i.textRole??(i.start===0&&i.y===-28&&i.style.size===6&&i.style.box===48?'title':'subtitle')
export function addText(f:Film,c:Cue,hint?:string,style?:Style){
  const i=newItem('',Math.max(0,c.start),Math.max(1,c.end-c.start))
  i.textRole='subtitle';i.text=c.text;i.name=c.text.slice(0,48)||'字幕';i.y=35
  if(style)i.style={...style}
  i.track=ensureTrack(f,'text',i.start,i.length,hint).id
  f.items.push(i);return i
}
// Restrict the original smoothstep to a subinterval. The factored difference
// avoids loss of precision on short cuts close to an easing endpoint.
function smooth(t:number,curve?:[number,number]){
  if(!curve)return t*t*(3-2*t)
  const [a,b]=curve
  const delta=(h:number)=>h*(6*a*(1-a)+h*(3-6*a-2*h))
  return delta((b-a)*t)/delta(b-a)
}
export function tween(i:Item,ms:number):Tween{
  const keys=i.keys
  if(!keys.length)return pose(i)
  let j=0
  while(j<keys.length&&keys[j].at<=ms)j++
  if(!j)return pose(keys[0])
  if(j===keys.length)return pose(keys[j-1])
  const a=keys[j-1],b=keys[j]
  let p=limit((ms-a.at)/(b.at-a.at),0,1)
  if(a.ease==='hold')p=0
  if(a.ease==='smooth')p=smooth(p,a.curve)
  const result=pose(a)
  for(const k of Object.keys(result) as (keyof Tween)[])result[k]=round(a[k]+(b[k]-a[k])*p)
  return result
}
export function putKey(i:Item,at:number,change:Partial<Tween>={},ease?:Key['ease']){
  at=limit(Math.round(at),0,i.length)
  const k=i.keys.find(v=>v.at===at)
  const value={...tween(i,at),...change,at,ease:ease||k?.ease||'linear' as const,...(!ease&&k?.curve?{curve:k.curve}:{})}
  i.keys=i.keys.filter(v=>v.at!==at).concat(value).sort((a,b)=>a.at-b.at)
}
export const rateAt=(i:Item,t:number)=>i.speed+(i.endSpeed-i.speed)*limit(t/i.length,0,1)
export const advanced=(i:Item,dt:number)=>dt*(i.speed+rateAt(i,dt))/2
export const span=(i:Item)=>i.freeze?0:advanced(i,i.length)
export function sourceTime(i:Item,dt:number){
  const z=limit(dt,0,i.length)
  return Math.max(0,i.offset+(i.freeze?0:i.reverse?span(i)-advanced(i,z):advanced(i,z)))
}
export function mapSource(i:Item,at:number){
  let low=0,high=i.length
  for(let j=0;j<26;j++){
    const m=(low+high)/2
    if((sourceTime(i,m)<at)!==i.reverse)low=m;else high=m
  }
  return Math.round((low+high)/2)
}
export function transitionSpan(i:Item,side:'intro'|'outro'){
  const ms=i[side==='intro'?'introMs':'outroMs']
  return i[side==='intro'?'introAt':'outroAt']===undefined?Math.min(i.length,ms):ms
}
function sliceEffects(i:Item,out:Item,from:number,tail:number){
  for(const [mode,span,offset,removed] of [['intro','introMs','introAt',from],['outro','outroMs','outroAt',tail]] as const){
    const elapsed=(i[offset]??0)+removed
    const duration=transitionSpan(i,mode)
    if(i[mode]==='cut'||elapsed>=duration){
      out[mode]='cut';out[offset]=undefined
    }else if(elapsed||duration>out.length){
      out[span]=duration;out[offset]=elapsed
    }
  }
  for(const [fade,offset,removed] of [['fadeIn','fadeInAt',from],['fadeOut','fadeOutAt',tail]] as const){
    const elapsed=(i[offset]??0)+removed
    if(elapsed>=i[fade]){out[fade]=0;out[offset]=undefined}
    else if(elapsed)out[offset]=elapsed
  }
}
export function section(i:Item,from:number,to:number){
  if(!Number.isInteger(from)||!Number.isInteger(to)||from<0||from>=to||to>i.length)throw Error('无效的片段范围。')
  const out=structuredClone(i)
  out.start+=from;out.length=to-from
  if(usable(i)&&!i.freeze){
    out.offset=round(sourceTime(i,i.reverse?to:from));out.speed=rateAt(i,from);out.endSpeed=rateAt(i,to)
  }
  if(i.keys.length){
    out.keys=i.keys.filter(k=>k.at>from&&k.at<to).map(k=>({...k,at:k.at-from}))
    const first=i.keys[0],last=i.keys.at(-1)!
    if(from>=first.at)out.keys.unshift({...tween(i,from),at:0,ease:i.keys.findLast(k=>k.at<=from)!.ease})
    if(to<=last.at)out.keys.push({...tween(i,to),at:out.length,ease:'linear'})
    let j=0
    for(let n=0;n<out.keys.length-1;n++){
      const k=out.keys[n],start=k.at+from,end=out.keys[n+1].at+from
      while(j<i.keys.length&&i.keys[j].at<=start)j++
      const a=i.keys[j-1],b=i.keys[j]
      if(!a||!b||a.ease!=='smooth')continue
      const [lo,hi]=a.curve||[0,1]
      const at=(ms:number)=>ms===b.at?hi:lo+(hi-lo)*(ms-a.at)/(b.at-a.at)
      k.curve=[at(start),at(end)]
    }
  }
  sliceEffects(i,out,from,i.length-to)
  return out
}
export function split(f:Film,id:string,time:number){
  const i=f.items.find(c=>c.id===id)
  time=Math.round(time)
  if(!i||!Number.isFinite(time)||trackOf(f,i).locked||time<=i.start||time>=endOf(i))return
  const p=time-i.start,left=section(i,0,p),right=section(i,p,i.length)
  right.id=ids()
  f.items.splice(f.items.indexOf(i),1,left,right)
  return right
}
// Make a real overlap using only already selected frames. The incoming head
// lives immediately above the source track and stays independently editable.
export function overlap(f:Film,id:string){
  const item=f.items.find(i=>i.id===id)
  if(!item||lane(item)!=='video')throw Error('请选择相邻的两段画面中的后一段。')
  const row=trackOf(f,item)
  if(row.locked)throw Error('请先解锁画面轨道。')
  const prior=f.items.find(i=>i.track===row.id&&endOf(i)===item.start)
  if(!prior)throw Error('需要与上一段画面首尾相接。')
  const len=Math.round(item.introMs)
  if(len<1||len>=item.length||len>=prior.length)throw Error('入场时长需要短于相邻的两段画面。')
  if(!['dissolve','slide','wipe','zoom'].includes(item.intro))throw Error('请选择叠化、滑动、擦除或缩放。')
  const pos=f.tracks.indexOf(row),at=item.start-len
  const overlays=f.tracks.filter(v=>v.transitionFor===row.id)
  const linked=f.items.filter(i=>overlays.some(t=>t.id===i.track)&&i.start>=endOf(item))
  if(linked.some(i=>trackOf(f,i).locked))throw Error('需要先解锁后续交叠片段所在的轨道。')
  let upper=f.tracks[pos+1]
  if(!upper||upper.transitionFor!==row.id||upper.locked||upper.gain!==row.gain||upper.hidden!==row.hidden||upper.muted!==row.muted||
    !canPlace(f,upper.id,at,len)){
    if(f.tracks.length>=32)throw Error('请先保留一条空余轨道。')
    upper={...newTrack('video','交叠画面'),transitionFor:row.id,gain:row.gain,hidden:row.hidden,muted:row.muted}
    f.tracks.splice(pos+1,0,upper)
  }
  const head=section(item,0,len),rest=section(item,len,item.length)
  head.id=ids();head.track=upper.id;head.start=at;head.introMs=len
  head.fadeIn=len;prior.fadeOut=len;prior.outro='cut'
  delete head.fadeInAt;delete head.introAt;delete prior.fadeOutAt;delete prior.outroAt
  for(const i of f.items)if(i.track===row.id&&i.start>=endOf(item))i.start-=len
  for(const i of linked)i.start-=len
  rest.start=item.start
  Object.assign(item,rest)
  f.items.push(head)
  return head
}
export function fitLength(f:Film,i:Item,length:number,ripple=true){
  length=Math.round(length)
  if(length<=0)throw Error('片段时长需大于零。')
  const delta=length-i.length
  if(!delta)return
  if(ripple){
    for(const other of f.items)if(other.track===i.track&&other.id!==i.id&&other.start>=endOf(i))other.start+=delta
  }else if(!canPlace(f,i.track,i.start,length,[i.id]))throw Error('片段重叠。')
  for(const k of i.keys)k.at=Math.round(k.at*length/i.length)
  i.keys=i.keys.filter((k,n,a)=>n===0||a[n-1].at!==k.at)
  i.length=length
}
export function retime(f:Film,i:Item,speed:number,endSpeed=speed){
  if(!usable(i)||i.freeze)return
  const length=span(i)/((speed+endSpeed)/2)
  fitLength(f,i,Math.max(1,Math.round(length)))
  i.speed=speed;i.endSpeed=endSpeed
}
export function trimEdge(f:Film,i:Item,edge:'left'|'right',time:number,duration:number){
  const list=ordered(f,i.track),idx=list.indexOf(i),left=edge==='left'
  time=Math.round(limit(time,left?(idx?endOf(list[idx-1]):0):i.start+1,left?endOf(i)-1:(list[idx+1]?.start??86400000)))
  if(time>=i.start&&time<=endOf(i)){
    Object.assign(i,section(i,left?time-i.start:0,left?i.length:time-i.start))
    return
  }
  let extra=left?i.start-time:time-endOf(i)
  if(usable(i)&&!i.freeze){
    const fromStart=left!==i.reverse
    const room=fromStart?i.offset:duration-i.offset-span(i)
    extra=Math.max(0,Math.min(extra,Math.floor(room/((i.speed+i.endSpeed)/2))))
    if(fromStart)i.offset=Math.max(0,i.offset-extra*(i.speed+i.endSpeed)/2)
  }
  if(left){i.start-=extra;for(const k of i.keys)k.at+=extra}
  i.length+=extra
}
export function trimAtCursor(f:Film,selection:string[],at:number,edge:'left'|'right'){
  if(selection.length!==1||!Number.isSafeInteger(at))return false
  const i=f.items.find(i=>i.id===selection[0])
  if(!i||trackOf(f,i).locked||at<=i.start||at>=endOf(i))return false
  // Interior trim only. No neighbouring clip or gap changes.
  trimEdge(f,i,edge,at,endOf(i))
  return true
}
export function removeItems(f:Film,selected:string[],ripple=false){
  const removed=f.items.filter(i=>selected.includes(i.id)&&!trackOf(f,i).locked)
  f.items=f.items.filter(i=>!removed.includes(i))
  if(ripple)for(const i of f.items){
    i.start-=removed.reduce((n,v)=>n+(v.track===i.track&&v.start<i.start?v.length:0),0)
  }
}
export function removeRange(f:Film,a:number,b:number){
  // Transcript editing removes exactly the same time interval on unlocked tracks.
  if(!Number.isSafeInteger(a)||!Number.isSafeInteger(b)||a<0||a>=b||b>86400000)throw Error('无效的删除范围。')
  for(const i of [...f.items])if(!trackOf(f,i).locked){
    if(i.start<b&&endOf(i)>b)split(f,i.id,b)
    if(i.start<a&&endOf(i)>a)split(f,i.id,a)
  }
  f.items=f.items.filter(i=>trackOf(f,i).locked||i.start<a||i.start>=b)
  for(const i of f.items)if(i.start>=b&&!trackOf(f,i).locked)i.start-=b-a
  f.markers=f.markers.filter(m=>m.at<a||m.at>=b).map(m=>m.at>=b?{...m,at:m.at-(b-a)}:m)
}
export const presets=[
  ['横屏 1080P',1920,1080],['抖音 / 短视频',1080,1920],['小红书 3:4',1080,1440],['B 站 16:9',1920,1080],
  ['方形 1:1',1080,1080],['标清 4:3',1280,960],['横屏 720P',1280,720],['2K',2560,1440],['4K UHD',3840,2160]
] as const
export function exportDefaults(f:Film):RenderSettings{
  return {width:f.width,height:f.height,fps:f.fps,codec:'h264',bitrate:0,audioBitrate:192,device:'auto',start:0,end:total(f),name:f.name}
}
export const formatTime=(ms:number)=>{
  const n=Math.max(0,Math.round(ms))
  return [Math.floor(n/3600000),Math.floor(n/60000)%60,Math.floor(n/1000)%60].map(v=>String(v).padStart(2,'0')).join(':')+'.'+String(n%1000).padStart(3,'0')
}
export function parseTime(value:string){
  const parts=value.replace(',','.').trim().split(':')
  return !parts.length||parts.length>3||parts.some(p=>!/^\d+(?:\.\d+)?$/.test(p))?NaN:Math.round(parts.reduce((a,b)=>a*60+Number(b),0)*1000)
}

export type Brief={name:string;queries:string[];seconds:number;count:number;ratio:'16:9'|'9:16'|'1:1'|'3:4'|'4:3';
  silent:boolean;title:string;fade:boolean;captions?:boolean;chosen?:{asset:string;start:number;end?:number}[]}
export type RoughPlan={film:Film;shots:(Hit&{usedStart:number;usedEnd:number})[];requested:number;actual:number;notes:string[]}
export const defaultBrief=():Brief=>({name:'智能粗剪',queries:[],seconds:30,count:8,ratio:'9:16',silent:true,title:'',fade:true})
export function remapCues(i:Item,cues:Cue[]){
  if(i.freeze)return []
  return cues.flatMap(c=>{
    const a=mapSource(i,c.start),b=mapSource(i,c.end)
    return a===b?[]:[{start:i.start+Math.min(a,b),end:i.start+Math.max(a,b),text:c.text}]
  }).sort((a,b)=>a.start-b.start)
}
export const matchPattern=(pattern:string,a:Asset,n:number,category:string,shot=0)=>
  pattern.replace(/\{(名称|序号|分类|镜头|编号)\}/g,(_,key:string)=>({名称:a.title,序号:String(n).padStart(3,'0'),分类:category,镜头:String(shot||1).padStart(3,'0'),编号:a.id.slice(0,6)})[key]||'')
