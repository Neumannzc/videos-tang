// Only transfer explicitly chosen fields. Never copy timing, identity, text,
// source references or animation curves from the source clip.
import {textRole,trackOf,round,type Film,type Item,type Grade,type Style} from './model'

export type Scope='current'|'selected'|'track'
export type Group='font'|'paint'|'position'|'grade'
export type Attributes={width:number;height:number} & (
  {kind:'text';role:ReturnType<typeof textRole>;style:Style;x:number;y:number} |
  {kind:'visual';grade:Grade}
)

export function captureAttributes(f:Film,i:Item):Attributes{
  const size={width:f.width,height:f.height}
  if(i.kind==='text')return {...size,kind:'text',role:textRole(i),style:{...i.style},x:i.x,y:i.y}
  if(i.kind==='video'||i.kind==='image')return {...size,kind:'visual',grade:{...i.grade}}
  throw Error('声音片段不支持这组属性。')
}

export function attributeTargets(f:Film,source:Item,sel:string[],scope:Scope,a:Attributes,legacy=false){
  const ids=new Set(sel)
  const match=(v:Item)=>{
    if(trackOf(f,v).locked)return false
    if(a.kind==='visual')return v.kind==='video'||v.kind==='image'
    if(v.kind!=='text'||textRole(v)!==a.role)return false
    // An old project may lack a role. The inferred type is enough for
    // individual editing, but bulk changes require an explicit choice.
    return scope==='current'||!!v.textRole||legacy
  }
  if(scope==='current')return match(source)?[source]:[]
  return f.items.filter(v=>(scope==='track'?v.track===source.track:ids.has(v.id))&&match(v))
}

const fontFields=['size','font','bold','italic','align'] as const
const paintFields=['color','edge','stroke','background','box','shadow'] as const
function assign<K extends keyof Style>(to:Style,from:Style,k:K){to[k]=from[k]}

export function groupedStyle(current:Style,source:Style,groups:Group[]){
  const next={...current}
  if(groups.includes('font'))for(const k of fontFields)assign(next,source,k)
  if(groups.includes('paint'))for(const k of paintFields)assign(next,source,k)
  return next
}

export function applyAttributes(f:Film,id:string,sel:string[],scope:Scope,a:Attributes,groups:Group[],legacy=false){
  const i=f.items.find(v=>v.id===id)
  if(!i||trackOf(f,i).locked)throw Error('当前片段已改变或锁定。')
  const targets=attributeTargets(f,i,sel,scope,a,legacy)
  for(const v of targets){
    if(a.kind==='visual'){
      if(groups.includes('grade'))v.grade={...a.grade}
      continue
    }
    v.style=groupedStyle(v.style,a.style,groups)
    if(groups.includes('position')&&(v.x!==a.x||v.y!==a.y)){
      // Translate the existing animation together, retaining key spacing and easing.
      for(const key of v.keys){
        const x=round(key.x+a.x-v.x),y=round(key.y+a.y-v.y)
        if(Math.abs(x)>300||Math.abs(y)>300)throw Error('有关键帧将移出允许范围，请取消「包含位置」。')
        key.x=x;key.y=y
      }
      v.x=a.x;v.y=a.y
    }
  }
}
