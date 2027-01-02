import {createContext,useContext,useEffect,useMemo,useRef,useState} from 'react'
import type {Painted} from '../../../../packages/studio/regions'
import type {Attributes} from '../../../../packages/studio/attributes'
import type {Band} from './previews'
import {rememberPosition} from './position'
import {beforeLeaving,flushStudio} from './saving'
import {call,desk,type Asset,type EditPoint} from '../common'
import type {Detail} from '../../../../packages/workflow/model'
import {addMedia,addText,addFromBin,trimAtCursor,type SourceRange,canPlace,endOf,ensureTrack,ids,lane,limit,ordered,project,removeItems,reviewTime,sourceTime,split,total,trackOf,
  type Cue,type Film,type Item,type TrackKind,newTrack} from '../../../../packages/studio/model'

export type PreparedTake={roll:()=>Promise<number>;release:()=>void}
export type Start={id?:string;add?:string;seq:number;focus?:EditPoint}
type Edit=(f:Film)=>void
type Snapshot={film:Film;ids:string[];row:string;panel:string}
type State={film:Film;revision:number;saving:number;error:string;history:Snapshot[];again:Snapshot[];last:string;when:number}
const openState=(f:Film):State=>({film:f,revision:f.revision,saving:0,error:'',history:[],again:[],last:'',when:0})
function check(f:Film){
  if(f.tracks.length>32||f.items.length>10000||total(f)>86400000)throw Error('工程超过 32 条轨道、10000 个片段或 24 小时，请拆分工程。')
  if(f.width*f.height>16777216)throw Error('画布像素过多，请先缩小另一边。')
  for(const row of f.tracks){
    let last=0
    for(const i of ordered(f,row.id)){
      if(i.start<last||i.length<1)throw Error('同一轨道不能重叠。换一条轨道，或调整起止位置。')
      last=endOf(i)
    }
  }
}
export function useCut(start:Start){
  const {lib,data,app,toast,act,ask,open,refresh,produce}=desk()
  const [origin,link]=useState<EditPoint>()
  const [returning,returningToReview]=useState(false)
  const state=useRef<State|undefined>(undefined)
  const prepareVoice=useRef<((cancelled:()=>boolean)=>Promise<PreparedTake|undefined>)|null>(null)
  const [narrating,following]=useState(false)
  // During a take the audio clock drives the monitor directly. The disabled
  // inspector and timeline can refresh less often without slowing that clock.
  const take=useRef<{at?:number;lead?:number;painted?:number;frame?:(t:number)=>void;needle?:(t:number)=>void}>({})
  const hover=useRef<((ms?:number)=>void)|null>(null)
  const cancelGesture=useRef<(()=>void)|null>(null)
  const [target,updateTarget]=useState<{id?:string;at?:number}>()
  const locate=(id?:string,at?:number)=>updateTarget({id,at})
  const [ranges,setRanges]=useState<Record<string,SourceRange|undefined>>({})
  const rangeKey=useRef<((edge:'from'|'to')=>void)|null>(null)
  const dropTrack=useRef<((asset:Asset,x:number,track:string,sound:boolean)=>void)|null>(null)
  const [f,show]=useState<Film>()
  const [playing,play]=useState(false)
  const [ms,time]=useState(0)
  const [sel,select]=useState<string[]>([])
  const [stamp,notice]=useState('正在打开…')
  const [panel,tab]=useState('基础')
  const [source,tool]=useState('素材')
  const [loading,load]=useState(true)
  const [opened,arrived]=useState(start.seq)
  // An explicit jump can reopen the same cue. Keep the previous session
  // mounted for its save guards, but don't accept input into the old revision.
  const opening=start.id!==undefined&&opened!==start.seq
  const [snap,snapping]=useState(true)
  const [row,chooseRow]=useState('')
  const [bands,setBands]=useState<Band[]>([])
  const [view,setView]=useState<'full'|'compact'|'cinema'>('full')
  const pending=useRef<Promise<boolean>>(Promise.resolve(true))
  const [report,typeset]=useState<{film:Film;at:number;regions:Painted[]}>()
  const [copied,setCopied]=useState<Attributes>()
  const clipboard=useRef<Item[]>([])
  const input=useRef(0)
  const assets=useMemo(()=>new Map(lib.assets.map(a=>[a.id,a])),[lib.assets])
  const asset=(id?:string)=>id?assets.get(id):undefined
  const film=f!
  const items=useMemo(()=>{
    if(!film||!sel.length)return []
    const ids=new Set(sel)
    return film.items.filter(i=>ids.has(i.id))
  },[film,sel])
  const current=items.find(i=>i.id===sel.at(-1))||items.at(-1)
  const locked=!!current&&trackOf(film,current).locked
  const length=useMemo(()=>film?total(film):0,[film])
  const cursor=useRef<{film:Film;id?:string;ms:number}|undefined>(undefined)
  if(app==='studio'&&film)cursor.current={film,id:current?.id,ms}
  const remember=()=>{
    const doc=state.current,here=cursor.current
    if(doc&&here?.film===doc.film&&!doc.saving&&!doc.error)
      rememberPosition(lib.id,doc.film,doc.revision,here.ms,here.id)
  }
  useEffect(()=>app==='studio'?remember:undefined,[app,lib.id])
  const seek=(at:number)=>{play(false);time(Math.round(limit(at,0,86400000)))}
  const pick=(i?:Item,jump=false)=>{
    cancelGesture.current?.()
    if(jump&&i)locate(i.id,i.start)
    select(i?[i.id]:[])
    if(i){
      chooseRow(i.track)
      if(jump)seek(i.kind==='text'?reviewTime(i,i.start,film.fps):i.start)
      if(i.kind==='text')tab('文字')
      else if(i.kind==='audio')tab('音频')
      else if(panel==='文字'||panel==='画布')tab('基础')
    }else tab('画布')
  }
  function ready(next:Film,focus?:EditPoint){
    cancelGesture.current?.()
    updateTarget(undefined);link(undefined);setRanges({})
    state.current=openState(next)
    pending.current=Promise.resolve(true)
    show(next);seek(0);select([]);chooseRow(next.tracks[0].id);tab('画布')
    notice('已保存 · v'+next.revision);load(false)
    if(focus)goTo(focus)
  }
  function goTo(focus:EditPoint){
    const doc=state.current
    if(!doc||doc.saving||doc.error)return
    const next=doc.film
    const item=next.items.find(v=>v.id===focus.item)
    const clip=next.items.find(v=>v.id===focus.clip)
    if(focus.film!==next.id||focus.revision!==doc.revision||
      (focus.item&&!item)||(focus.clip&&!clip)||(focus.asset&&focus.asset!==clip?.asset)){
      toast('版本或镜头已变化，已取消旧定位。请刷新后重新选择。',true)
      return
    }
    if(focus.production)link(focus)
    setView('full')
    pick(item)
    const at=item?reviewTime(item,focus.at,next.fps):focus.at
    seek(at);locate(item?.id,at)
    if(item?.kind==='text')tool('字幕')
  }
  function write(doc:State,checkpoint=false){
    const snapshot=doc.film
    if(checkpoint)doc.last=''
    doc.saving++;notice('正在保存…')
    // Serialize revisions even if another control fires before the reply.
    const job=pending.current.then(async previous=>{
      if(!checkpoint&&snapshot!==doc.film){doc.saving--;return previous}
      if(!previous&&doc.error&&!checkpoint){doc.saving--;notice('保存失败 · 另存副本');return false}
      try{
        const result=await call<{revision:number;updated:number}>('studio.save',{film:{...snapshot,revision:doc.revision},checkpoint})
        doc.revision=result.revision;doc.error=''
        doc.saving--
        if(state.current===doc&&!doc.saving)notice('已保存 · v'+doc.revision)
        return true
      }catch(e){
        doc.saving--;doc.error=(e as Error).message
        if(state.current===doc)notice('保存失败 · 另存副本')
        toast('工程未保存。'+doc.error,true)
        void refresh()
        return false
      }
    })
    pending.current=job
    return job
  }
  const flush=async()=>{
    cancelGesture.current?.()
    while(true){
      const p=pending.current,result=await p
      if(p===pending.current){if(result)remember();return result}
    }
  }
  useEffect(()=>beforeLeaving(flush),[])
  const paused=!!data.problem||lib.jobs.some(j=>['queued','running'].includes(j.state)&&['backup','scan','migration','pack','unpack'].includes(j.kind))
  useEffect(()=>{
    const doc=state.current
    if(!paused&&doc?.error&&!doc.saving)void write(doc,true)
  },[paused])
  const save=async(checkpoint=false)=>{
    const doc=state.current
    if(!doc)return false
    const ok=checkpoint?await write(doc,true):await flush()
    if(checkpoint&&ok)toast('已保存历史版本')
    return ok
  }
  // Autosaves advance doc.revision without changing the film used for undo.
  // Pin the revision that actually belongs to the visible edit.
  const forExport=async()=>{
    const doc=state.current
    if(!doc||!await flush()){
      toast('请先保存工程，再导出。',true)
      return
    }
    if(state.current!==doc||doc.film!==film){
      toast('工程已变化，请核对后重新打开导出。',true)
      return
    }
    return {...film,revision:doc.revision}
  }
  const returnToReview=async()=>{
    const doc=state.current,id=origin?.production
    if(returning||!origin||!id||!doc)return
    returningToReview(true)
    try{
      if(!await flushStudio())return toast('当前工程尚未保存，请先重试或另存。',true)
      const {revision,film}=doc
      const current=await act<Detail>('video.production_status',{id})
      if(!current||state.current!==doc)return
      if(current.film!==film.id||current.currentRevision!==revision||film!==doc.film)
        return toast('工程已变化，请先核对最新版本。',true)
      if(current.revision!==revision){
        if(current.state!=='review'||current.revision!==origin.revision)
          return toast('该任务版本或状态已变，请在制作中心核对。',true)
        if(!await act('video.control_video',{id,action:'refresh',revision}))return
      }
      if(state.current!==doc||film!==doc.film)return
      const item=film.items.find(v=>v.id===origin.item)
      const shot=film.items.find(v=>v.id===origin.clip)
      if((origin.item&&!item)||(origin.clip&&!shot)||(origin.asset&&origin.asset!==shot?.asset)){
        toast('原对象已删除或镜头已替换，请在新版审片重新定位。',true)
        return produce(id)
      }
      produce(id,undefined,undefined,{...origin,revision,at:item?.start??origin.at})
    }finally{returningToReview(false)}
  }
  const duplicate=async()=>{
    const doc=state.current
    if(!doc)return
    const name=await ask({title:'另存工程副本',value:doc.film.name.slice(0,44)+' · 副本',accept:'另存'})
    if(!name)return
    const next=await act<Film>('studio.create',{film:{...doc.film,name},recover:true})
    if(next)ready(next)
  }
  const commit=(doc:State,next:Film,merge:string)=>{
      if(!merge||merge!==doc.last||Date.now()-doc.when>650){
        doc.history.push({film:doc.film,ids:sel,row,panel})
        const max=Math.max(5,Math.min(100,Math.floor(25000/Math.max(1,next.items.length))))
        if(doc.history.length>max)doc.history.splice(0,doc.history.length-max)
      }
      doc.last=merge;doc.when=Date.now();doc.again=[]
      doc.film=next
      play(false);show(next);void write(doc)
      return true
  }
  const change=(edit:Edit,merge='')=>{
    const doc=state.current
    if(!doc)return false
    try{
      const next=structuredClone(doc.film)
      edit(next)
      check(next)
      if(JSON.stringify(next)===JSON.stringify(doc.film))return true
      return commit(doc,next,merge)
    }catch(e){toast((e as Error).message,true);return false}
  }
  // Cursor drags and text edits do not change timing, media or track membership.
  // Clone only the affected object. Every retained history snapshot stays immutable.
  const changeContent=(apply:(item:Item)=>void,merge='')=>{
    const doc=state.current
    if(!doc||!current||locked||doc.film!==film)return false
    const item=structuredClone(current)
    apply(item)
    if(JSON.stringify(item)===JSON.stringify(current))return true
    const next={...film,items:film.items.map(i=>i===current?item:i)}
    return commit(doc,next,merge&&item.id+merge)
  }
  const modify=(fn:(i:Item,f:Film)=>void,key='')=>{
    if(!current)return false
    if(locked){toast('请先解锁轨道。',true);return false}
    return change(next=>fn(next.items.find(i=>i.id===current.id)!,next),key&&current.id+key)
  }
  const undo=(redo=false)=>{
    const doc=state.current
    if(!doc)return
    const stack=redo?doc.again:doc.history,other=redo?doc.history:doc.again
    const next=stack.pop()
    if(!next)return
    other.push({film:doc.film,ids:sel,row,panel});doc.film=next.film;doc.last=''
    play(false);show(next.film);void write(doc)
    select(next.ids);chooseRow(next.row);tab(next.panel)
    const restored=next.film.items.find(i=>i.id===next.ids.at(-1))
    if(restored)locate(restored.id,ms>=restored.start&&ms<endOf(restored)?ms:restored.start)
  }
  const add=(a:Asset,at?:number,hint?:string,offset=0,duration?:number)=>{
    let created:Item|undefined
    const ok=change(next=>{
      created=addMedia(next,a,at,hint||row,offset,duration)
    })
    if(ok&&created)pick(created,true)
    return ok&&!!created
  }
  const insertMedia=(a:Asset,at?:number,hint?:string,sound=false)=>{
    let created:Item|undefined
    if(change(next=>{
      created=addFromBin(next,a,ranges[a.id],at,hint||row,sound)
    })&&created)pick(created,true)
  }
  const trim=(edge:'left'|'right')=>{
    if(!current||sel.length!==1||locked||ms<=current.start||ms>=endOf(current))return
    change(next=>trimAtCursor(next,sel,ms,edge))
  }
  const insertText=(c?:Cue)=>{
    let out:Item|undefined
    if(change(next=>{out=addText(next,c||{text:'在这里输入文字',start:ms,end:ms+3000},row);if(!c)out.textRole='text'}))pick(out,true)
  }
  const addTrack=(kind:TrackKind)=>{
    const t=newTrack(kind,({audio:'音频',video:'画面',text:'字幕'})[kind]+' '+(film.tracks.filter(r=>r.kind===kind).length+1))
    if(change(next=>next.tracks.push(t)))chooseRow(t.id)
  }
  const cut=()=>{
    const matches=film.items.filter(i=>(!items.length||sel.includes(i.id))&&i.start<ms&&endOf(i)>ms&&!trackOf(film,i).locked)
    if(!matches.length)return toast('将播放头移到片段内部，再进行分割。')
    const selected:string[]=[]
    if(change(next=>{for(const i of matches){const r=split(next,i.id,ms);if(r)selected.push(r.id)}}))select(selected)
  }
  const remove=(ripple=false)=>{
    if(!items.length)return
    if(items.every(i=>trackOf(film,i).locked))return toast('请先解锁轨道。',true)
    if(change(next=>removeItems(next,sel,ripple)))select([])
  }
  const copy=(take=false)=>{
    clipboard.current=structuredClone(items)
    if(items.length)toast('已复制 '+items.length+' 个片段')
    if(take)remove()
  }
  const paste=(duplicates=false)=>{
    const clips=duplicates?items:clipboard.current
    if(!clips.length)return toast('请先选择并复制片段。')
    const begin=Math.min(...clips.map(i=>i.start)),at=duplicates?Math.max(...clips.map(endOf)):ms
    const idsOut:string[]=[]
    if(change(next=>{
      for(const old of clips){
        const i=structuredClone(old)
        i.id=ids();i.start=at+i.start-begin
        i.track=ensureTrack(next,lane(i),i.start,i.length,i.track).id
        next.items.push(i);idsOut.push(i.id)
      }
    })){select(idsOut);seek(at)}
  }
  const detach=()=>{
    if(!current||!asset(current.asset)?.audio||current.kind!=='video'||current.freeze)return
    let out:Item|undefined
    if(modify((i,next)=>{
      const v=structuredClone(i)
      v.id=ids();v.kind='audio';v.name='原声 · '+i.name.slice(0,170);v.silent=false
      v.track=ensureTrack(next,'audio',i.start,i.length).id
      i.silent=true;next.items.push(v);out=v
    }))pick(out)
  }
  const freeze=()=>{
    if(!current||current.kind!=='video'||current.freeze)return
    let out:Item|undefined
    if(modify((i,next)=>{
      const a=asset(i.asset)!
      const dt=limit(ms-i.start,0,i.length-1),offset=Math.min(sourceTime(i,dt),a.duration-1)
      const at=i.start+dt
      if(dt)split(next,i.id,at)
      for(const it of next.items)if(it.track===i.track&&it.start>=at)it.start+=2000
      const v=structuredClone(i)
      v.id=ids();v.start=at;v.length=2000;v.silent=true;v.freeze=true;v.offset=offset
      v.name='定格 · '+i.name.slice(0,170);v.reverse=false;v.speed=v.endSpeed=1;v.intro=v.outro='cut';v.keys=[]
      next.items.push(v);out=v
    }))pick(out,true)
  }
  const move=(selected:string[],d:number,dest?:string,overwrite?:Film)=>{
    const attempt=(next:Film)=>{
      const moving=next.items.filter(i=>selected.includes(i.id))
      for(const i of moving){
        if(trackOf(next,i).locked)throw Error('请先解锁轨道。')
        if(dest&&moving.length===1){
          const t=next.tracks.find(t=>t.id===dest)
          if(!t||t.locked||t.kind!==lane(i))throw Error('请选择同类型的未锁定轨道。')
          i.track=dest
        }
        if(!canPlace(next,i.track,i.start+d,i.length,selected))throw Error('此处已有片段，请改放到空位或使用新轨道。')
        i.start+=d
      }
    }
    if(overwrite){attempt(overwrite);return true}
    return change(attempt)
  }
  useEffect(()=>{
    const serial=++input.current
    const init=async()=>{
      try{
        if(!await flushStudio()){
          toast('请先结束录音或保存当前工程。',true)
          return
        }
        if(serial!==input.current)return
        if(start.id!==undefined||!state.current){
          const list=start.id?[]:await call<FilmCardStub[]>('studio.list',{grid:true})
          const id=start.id||list.find(v=>!v.damaged&&!v.archived)?.id
          const result=id?await call<Film>('studio.open',{id}):await call<Film>('studio.create',{film:project('未命名工程')})
          const original=result.revision===2&&result.transcriptBase?
            await act<Film|null>('studio.transcript',{id:result.id,op:'original'}):null
          if(serial!==input.current||!await flushStudio()||serial!==input.current)return
          ready(result,start.focus)
          if(original)state.current!.history.push({film:original,ids:[],row:original.tracks[0].id,panel:'画布'})
        }
        const a=asset(start.add)
        if(a&&serial===input.current)add(a)
      }catch(e){
        if(serial===input.current){toast((e as Error).message,true);load(false)}
      }finally{
        if(serial===input.current)arrived(start.seq)
      }
    }
    void init()
    return ()=>{input.current++}
  },[start.seq])
  useEffect(()=>{
    if(app!=='studio'){play(false);return}
    const doc=state.current
    if(opening||!doc||doc.error||doc.saving)return
    const serial=input.current
    void act<Film>('studio.open',{id:doc.film.id}).then(f=>{
      if(!f||serial!==input.current||state.current!==doc||doc.error||doc.saving||f.revision<=doc.revision)return
      // A concurrent rename may arrive together with timeline changes.
      // Carry local undo history forward only for a pure rename.
      const content=(v:Film)=>JSON.stringify({...v,name:'',updated:0,revision:0})
      if(doc.film.name!==f.name&&content(doc.film)===content(f)){
        for(const snapshot of [...doc.history,...doc.again])snapshot.film={...snapshot.film,name:f.name}
        doc.film=f;doc.revision=f.revision;show(doc.film);notice('已保存 · v'+doc.revision)
      }else ready(f)
    })
  },[app])
  const failure=!loading&&!f
  return {film,prepareVoice,narrating,following,take,hover,goTo,cancelGesture,report,typeset,target,locate,copied,setCopied,origin,returnToReview,returning,revision:state.current?.revision,
    savedRevision:state.current&&!state.current.saving&&!state.current.error?state.current.revision:0,playing,play,ms,time,seek,sel,select,current,locked,items,pick,length,ready,save,forExport,change,changeContent,modify,stamp,loading,opening,failure,duplicate,
    panel,tab,source,tool,snap,snapping,row,chooseRow,view,setView,bands,setBands,asset,add,insertMedia,ranges,setRanges,rangeKey,trim,dropTrack,addTrack,insertText,cut,remove,copy,paste,detach,freeze,move,
    canUndo:!!state.current?.history.length,canRedo:!!state.current?.again.length,undo,back:()=>open('projects')}
}
type FilmCardStub={id:string;damaged?:boolean;archived?:boolean}
export const Cut=createContext<ReturnType<typeof useCut>>(null!)
export const cutDesk=()=>useContext(Cut)
