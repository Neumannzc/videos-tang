import type {Asset} from '../../packages/core/types'
import {endOf,kindOf,lane,ordered,span,usable,type Film,type Item,type Tween,type RenderSettings} from '../../packages/studio/model'

function ensure(ok:unknown,msg:string): asserts ok { if(!ok) throw new Error(msg) }
function field(x:unknown,label='名称',optional=false,len=64){
  const value=String(x??'').trim().normalize('NFC')
  if(optional && !value)return ''
  ensure(value && [...value].length<=len && Buffer.byteLength(value)<=208 && !/[\\/:*?"<>|\x00-\x1f\x7f]/.test(value)
    && !value.startsWith('.') && !value.endsWith('.') && !/^(con|prn|aux|nul|com\d|lpt\d)(\.|$)/i.test(value),
    label+'不能为空、过长、以点开头，或包含文件名不支持的字符。')
  return value
}

export const isID=(value:unknown):value is string=>typeof value==='string'&&/^[a-f0-9]{32}$/.test(value)
export function checkID(value:string){ensure(isID(value),'编号无效。');return value}
export function range(n:number,a:number,b:number,integer=false,label='参数'){
  ensure(Number.isFinite(n)&&(!integer||Number.isSafeInteger(n))&&n>=a&&n<=b,label+'超出范围，应为 '+a+' 至 '+b+'。')
  return n
}
function string(v:string,max:number){ensure(typeof v==='string'&&v.length<=max&&!v.includes('\0'),'文本过长或格式无效。')}
function color(s:string){ensure(typeof s==='string'&&/^#[\da-f]{6}$/i.test(s),'请使用 6 位色值。')}
function validPose(k:Tween){
  range(k.x,-300,300);range(k.y,-300,300);range(k.scale,.1,1600);range(k.angle,-3600,3600)
  range(k.opacity,0,100);range(k.gain,0,400)
}
function validItem(i:Item){
  checkID(i.id);checkID(i.track)
  ensure(['text','video','audio','image'].includes(i.kind),'未知媒体类型。')
  if(i.kind!=='text'){
    checkID(i.asset!);ensure(typeof i.sha==='string'&&/^[0-9a-f]{64}$/.test(i.sha),'素材版本无效。')
  }
  string(i.name,512);string(i.text,6000)
  range(i.start,0,86400000,true,'片段位置');range(i.length,1,86400000,true,'片段时长')
  ensure(endOf(i)<=86400000,'时间线不能超过 24 小时。')
  range(i.offset,0,864000000);range(i.speed,.125,8);range(i.endSpeed,.125,8)
  validPose(i);range(i.fadeIn,0,86400000);range(i.fadeOut,0,86400000)
  for(const b of [i.freeze,i.reverse,i.silent,i.flipX,i.flipY,i.backdrop,i.duck,i.style.bold,i.style.italic,i.style.shadow,i.mask.invert])
    ensure(typeof b==='boolean','工程开关状态错误。')
  ensure(['contain','cover','stretch'].includes(i.fit),'画布填充模式无效。')
  const c=i.crop
  for(const v of [c.left,c.top,c.right,c.bottom])range(v,0,99)
  ensure(c.left+c.right<100&&c.top+c.bottom<100,'裁剪区域不能为空。')
  const g=i.grade
  for(const v of [g.light,g.warmth,g.highlights,g.shadows])range(v,-100,100)
  range(g.saturation,0,300);range(g.contrast,-100,200);range(g.hue,-180,180);range(g.blur,0,60)
  const m=i.mask
  ensure(['none','rect','circle','polygon'].includes(m.type),'蒙版类型无效。')
  range(m.cx,0,100);range(m.cy,0,100);range(m.w,.1,200);range(m.h,.1,200);range(m.soft,0,50)
  ensure(Array.isArray(m.points)&&m.points.length>=3&&m.points.length<=80,'多边形需要 3 至 80 个顶点。')
  for(const p of m.points){range(p[0],0,100);range(p[1],0,100)}
  const s=i.style
  color(s.color);color(s.edge);color(s.background)
  range(s.size,.2,80);range(s.box,0,100);range(s.stroke,0,40)
  ensure(['sans','serif','mono','wen'].includes(s.font)&&['left','center','right'].includes(s.align),'文字样式无效。')
  for(const v of [i.intro,i.outro])ensure(['cut','fade','dissolve','wipe','slide','zoom','flash'].includes(v),'转场无效。')
  range(i.introMs,1,60000);range(i.outroMs,1,60000)
  for(const [at,duration] of [[i.fadeInAt,i.fadeIn],[i.fadeOutAt,i.fadeOut],[i.introAt,i.introMs],[i.outroAt,i.outroMs]] as const){
    if(at!==undefined)range(at,0,duration,true,'片段效果偏移')
  }
  ensure(Array.isArray(i.keys)&&i.keys.length<=2048,'关键帧数量超限。')
  let last=-1
  for(const k of i.keys){
    validPose(k);range(k.at,0,i.length,true)
    if(k.curve!==undefined){
      ensure(Array.isArray(k.curve)&&k.curve.length===2&&k.ease==='smooth'&&k.curve[0]<k.curve[1],'关键帧曲线范围无效。')
      range(k.curve[0],0,1);range(k.curve[1],0,1)
    }
    ensure(k.at>last&&['linear','smooth','hold'].includes(k.ease),'关键帧排序或插值无效。')
    last=k.at
  }
}
export function validateFilm(f:Film){
  ensure(f?.schema===1&&isID(f.id)&&typeof f.name==='string'&&f.name===field(f.name,'工程名',false,80),'工程格式无效，请核对名称和版本。')
  range(f.revision,0,Number.MAX_SAFE_INTEGER,true);range(f.created,0,Number.MAX_SAFE_INTEGER,true);range(f.updated,0,Number.MAX_SAFE_INTEGER,true)
  string(f.note,2048);color(f.background)
  range(f.width,64,7680,true);range(f.height,64,7680,true);range(f.fps,1,120)
  ensure(!(f.width%2||f.height%2)&&f.width*f.height<=16777216,'画布尺寸应使用偶数，每帧最多 1677 万像素。')
  ensure(Array.isArray(f.tracks)&&f.tracks.length&&f.tracks.length<=32&&Array.isArray(f.items)&&f.items.length<=10000,'最多 32 条轨道和 10000 个片段。')
  const known=new Set<string>()
  for(const t of f.tracks){
    checkID(t.id);string(t.name,96)
    if(t.transitionFor!==undefined)checkID(t.transitionFor)
    ensure(['video','audio','text'].includes(t.kind)&&!known.has(t.id)&&typeof t.locked==='boolean'&&
      typeof t.hidden==='boolean'&&typeof t.muted==='boolean','轨道设置无效。')
    known.add(t.id);range(t.gain,0,400)
  }
  for(const i of f.items){
    validItem(i)
    ensure(!known.has(i.id)&&f.tracks.some(t=>t.id===i.track&&t.kind===lane(i)),'片段与轨道不匹配。')
    known.add(i.id)
  }
  for(const t of f.tracks){
    let prev=0
    for(const i of ordered(f,t.id)){
      ensure(i.start>=prev,'同一轨道的片段不能重叠。请移动到空位或新轨道。')
      prev=endOf(i)
    }
  }
  ensure(Array.isArray(f.markers)&&f.markers.length<=10000,'标记无效。')
  for(const m of f.markers){range(m.at,0,86400000,true);string(m.name,128)}
  ensure(JSON.stringify(f).length<=24*1024*1024,'工程过大，请拆分为多个工程。')
  return f
}
export function validateSource(i:Item,a:Asset){
  ensure(i.sha===a.sha&&!a.trashed&&!a.missing,'请重新定位工程引用的素材「'+i.name+'」。')
  const k=kindOf(a)
  ensure(i.kind===k||i.kind==='audio'&&a.audio,'素材类型不匹配。')
  if(usable(i))ensure(i.offset<a.duration&&i.offset+span(i)<=a.duration+8,'选段超过素材时长。')
}
export function validateOutput(s:RenderSettings,length:number){
  ensure(typeof s?.name==='string'&&s.name===field(s.name,'导出文件名',false,124),'请检查导出文件名。')
  range(s.start,0,length-1,true,'输出起点');range(s.end,s.start+1,length,true,'输出终点')
  range(s.width,64,7680,true);range(s.height,64,7680,true)
  ensure(!(s.width%2||s.height%2)&&s.width*s.height<=16777216,'输出宽高须为偶数，且不超过 1677 万像素。')
  range(s.fps,1,120);range(s.bitrate,0,250);range(s.audioBitrate,32,320,true)
  ensure(['h264','hevc','aac','mp3','wav'].includes(s.codec)&&['cpu','nvenc','auto'].includes(s.device),'编码选项无效。')
  return s
}
