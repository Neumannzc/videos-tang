import {useCallback,useEffect,useRef,useState} from 'react'
import {Check,ChevronDown,Play} from 'lucide-react'
import {clock,desk,Select} from './common'
import type {Artifact,Choice,Comparison,Cut,Detail,Quality} from '../../../packages/workflow/model'

export function Evidence({hit,query}:{hit:Choice;query:string}){
  const by={tag:'标签',caption:'台词',asset:'素材信息'}
  const exact=hit.exact&&by[hit.exact as keyof typeof by]
  const match=exact||((hit.semantic??0)>=.32?'图文相似度 '+hit.semantic!.toFixed(2):query?'未找到命中依据':'自动选片')
  return <small className="pd-evidence" title="相似度与画质分仅用于候选排序">
    {query?'要求「'+query+'」 · ':''}{match}{hit.evidence||hit.label?' · '+(hit.evidence||hit.label):''}
    {typeof hit.quality==='number'?' · 画质 '+hit.quality.toFixed(2):''}
  </small>
}

type Focus=(ms:number,play?:boolean,previous?:boolean)=>void
export function QualityList({quality,marks=[],seek,mark,disabled,edit}:{quality:Quality;marks?:string[];seek:Focus;mark:(k:string,value:boolean)=>void;disabled:boolean;edit?:(at:number,item?:string)=>void}){
  const rest=quality.issues.filter(i=>!marks.includes(i.id)).length
  return <details className="pd-sources pd-checks" open={!!rest&&rest<5}>
    <summary>质检 · {rest?'待看 '+rest+' 项':quality.issues.length?'提醒已核对':'未发现异常'} <ChevronDown/></summary>
    {quality.legacyRefresh&&<small>补检旧审片。声音与画面异常来自原视频，图层可见性和字幕边界按同版工程重新计算。</small>}
    <small>{quality.measured?'已检查黑场、冻结'+(quality.audio?'和静音':''):'部分检测不可用'} · 已核对字幕范围和分镜依据</small>
    {quality.issues.map(i=>{
      const checked=marks.includes(i.id)
      return <div key={i.id} className={'pd-check-item'+(checked?' verified':'')} data-issue={i.code}>
        <div className="bar">
          <button className="link" onClick={()=>seek(i.start,true)}><Play/>{clock(i.start,true)}{i.end!==undefined?' – '+clock(i.end,true):''}</button>
          {edit&&<button className="link pd-to-edit" onClick={()=>edit(i.start,i.clip)}>去精剪</button>}
          {i.code!=='analysisUnavailable'&&<button className="btn small flat" disabled={disabled} onClick={()=>mark(i.id,!checked)}>{checked?<><Check/>{disabled?'符合预期':'撤销预期'}</>:'标为预期'}</button>}
        </div>
        <div title={i.detail}>{i.message}</div>
      </div>
    })}
    {quality.truncated&&<div>只列出前 300 项提醒。</div>}
  </details>
}

export function useComparison(p?:Detail){
  const {act}=desk()
  const [compare,select]=useState<number>(),[version,set]=useState<Comparison>()
  const id=p?.id,revision=p?.revision
  useEffect(()=>{select(undefined)},[id,revision])
  useEffect(()=>{
    let active=true
    set(undefined)
    if(id&&revision&&revision>1&&p?.preview?.revision===revision){
      void act<Comparison>('review.compare',{id,revision,compare}).then(v=>{if(active&&v?.versions.length)set(v)})
    }
    return ()=>{active=false}
  },[act,id,revision,p?.preview?.revision,compare])
  return {version,select}
}

// Seek after metadata when switching review files. A short audition stops
// at the far side of the cut. Normal playback never inherits that stop.
export function useReviewPlayer(artifact?:Artifact,version?:Comparison){
  const video=useRef<HTMLVideoElement>(null)
  const [prior,watch]=useState<string>()
  const previous=!!version?.available&&prior===version?.id
  const media=previous?version?.id:artifact?.id
  const pending=useRef<{id:string;start:number;play:boolean}|undefined>(undefined)
  const stop=useRef<number|undefined>(undefined)
  const ready=useCallback(()=>{
    const el=video.current,request=pending.current
    if(!el||!el.readyState||!request||request.id!==el.dataset.source)return
    pending.current=undefined
    el.pause()
    el.currentTime=request.start
    if(request.play)void el.play().catch(()=>{stop.current=undefined})
  },[])
  const seek:Focus=(ms,play=false,older=false)=>{
    const id=older?version?.id:artifact?.id
    if(!id)return
    stop.current=play?(ms+1200)/1000:undefined
    pending.current={id,play,start:Math.max(0,ms-(play?1000:0))/1000}
    watch(older?id:undefined)
    if(media===id)ready()
  }
  const tick=()=>{
    const el=video.current
    if(el&&stop.current!==undefined&&el.currentTime>=stop.current){stop.current=undefined;el.pause()}
  }
  useEffect(()=>{
    watch(undefined);stop.current=undefined
    if(pending.current?.id!==artifact?.id)pending.current=undefined
  },[artifact?.id,version?.id])
  return {video,media,previous,seek,ready,tick,finish:()=>{stop.current=undefined}}
}

const range=(row:Cut)=>row.title+' · '+clock(row.offset,true)+(row.freeze?' 定格':' – '+clock(row.sourceOut??row.offset+row.length,true))+(row.reverse?' 倒放':'')
export function RevisionList({version:v,select,seek,current}:{version:Comparison;select:(n:number)=>void;seek:Focus;current:number}){
  const compact='(max-height:740px), (max-width:960px)'
  const [small,resize]=useState(()=>matchMedia(compact).matches)
  useEffect(()=>{
    const mq=matchMedia(compact)
    const layout=()=>resize(mq.matches)
    mq.addEventListener('change',layout)
    return ()=>mq.removeEventListener('change',layout)
  },[])
  return <details className="pd-sources pd-versions" open={!small&&!!v.changes?.length&&v.changes.length<=3}>
    <summary>版本对比 · v{v.revision} → v{current}{v.changes?' · '+v.changes.length+' 处镜头变更':''}<ChevronDown/></summary>
    <div className="bar">
      <Select label="对比审片版本" value={String(v.revision)} change={x=>select(Number(x))}>
        {v.versions.map(o=><option key={o.id} value={o.revision}>审片 v{o.revision}</option>)}
      </Select>
      <button className="link" disabled={!v.available} onClick={()=>seek(0,false,true)}>{v.available?'查看旧版':'旧文件不可用'}</button>
      <button className="link" onClick={()=>seek(0)}>查看本版</button>
    </div>
    {!v.changes?<small>旧版没有镜头快照，可播放对照。</small>:!v.changes.length?<small>原片与剪辑区间一致，文字和效果请播放核对。</small>:null}
    {v.changes?.map(({kind,before,after})=><div key={(after||before)!.clip} className="pd-check-item">
      <strong>{{added:'新增',removed:'移除',changed:'调整'}[kind]} · {clock((after||before)!.start,true)}</strong>
      {before&&<button className="link" disabled={!v.available} onClick={()=>seek(before.start,true,true)}><Play/>旧版 · {range(before)}</button>}
      {after&&<button className="link" onClick={()=>seek(after.start,true)}><Play/>本版 · {range(after)}</button>}
    </div>)}
  </details>
}
