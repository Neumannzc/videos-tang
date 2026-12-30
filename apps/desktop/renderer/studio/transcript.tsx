import {useEffect,useMemo,useRef,useState} from 'react'
import {ArrowDown,ArrowUp,FileUp,Play,Redo2,Search,Scissors,Undo2} from 'lucide-react'
import {call,desk,IconButton,Spinner,type Asset} from '../common'
import {formatTime,type Cue,type Film,type Insight} from '../../../../packages/studio/model'
import {NumberBox,Tick} from './fields'

type Span={start:number;end:number}
type Pause=Span&{remove:boolean}
export type SpeechDraft={
  cues:Cue[];order:number[];pauses:Pause[];lead:number;tail:number;trimEnds:boolean;db:number;min:number;detector:string
}
type Plan={ranges:(Span&{at:number})[];duration:number;removed:number}
const fresh=(cues:Cue[]):SpeechDraft=>({cues,order:cues.map((_,n)=>n),pauses:[],lead:120,tail:180,trimEnds:false,db:-36,min:600,detector:''})
const time=(ms:number)=>formatTime(ms).replace(/^00:/,'')
const between=({start,end}:Span)=>time(start)+' – '+time(end)
const pageSize=80
function Pager({count,page,show}:{count:number;page:number;show:(n:number)=>void}){
  if(count<=pageSize)return null
  return <div className="row small-gap"><button className="link" disabled={page===0} onClick={()=>show(page-1)}>上一页</button>
    <small>{page+1} / {Math.ceil(count/pageSize)}</small><button className="link" disabled={(page+1)*pageSize>=count} onClick={()=>show(page+1)}>下一页</button></div>
}
function prepare(list:Cue[],duration:number){
  const cues:Cue[]=[]
  for(const c of [...list].sort((a,b)=>a.start-b.start)){
    const t={start:Math.max(c.start,0),end:Math.min(c.end,duration),text:c.text.trim()}
    if(!t.text||t.start>=t.end)continue
    const prev=cues.at(-1)
    if(prev&&prev.end>t.start){
      prev.end=Math.max(prev.end,t.end)
      prev.text+='\n'+t.text
    }else cues.push(t)
  }
  return cues
}

export function Transcript({asset:a,info,drafts,seek,display,listen}:{
  asset:Asset;info?:Insight;drafts:Map<string,SpeechDraft>;seek:(s?:Span)=>void;display:()=>void;listen:(id?:string)=>void
}){
  const {act,toast,film,app,ask:deskAsk}=desk()
  const key=a.id+a.sha
  const [editing,edit]=useState(drafts.has(key))
  const [d,set]=useState(()=>drafts.get(key)??fresh(prepare(info?.subtitles??[],a.duration)))
  const [query,filter]=useState('')
  const [page,show]=useState(0),[pp,pausing]=useState(0)
  const [point,focus]=useState(0)
  const [busy,wait]=useState(''),[error,report]=useState('')
  const [plan,ready]=useState<Plan>()
  const serial=useRef(0),pending=useRef(false)
  const history=useRef<SpeechDraft[]>([]),redo=useRef<SpeechDraft[]>([])
  const {lead,tail,min,db,trimEnds,order,cues,pauses}=d
  const ids=cues.map((_,i)=>i),places=new Map(order.map((id,n)=>[id,n]))
  const matches=(i:number)=>cues[i].text.toLowerCase().includes(query.trim().toLowerCase())
  const rows=[...order,...ids.filter(id=>!places.has(id))].filter(matches)
  const cancel=()=>{
    serial.current++
    if(pending.current)void call('studio.transcript',{op:'cancel'}).catch(()=>{})
    pending.current=false;wait('')
  }
  useEffect(()=>{if(!drafts.has(key)&&info)set(fresh(prepare(info.subtitles,a.duration)))},[info?.at])
  useEffect(()=>{if(app!=='analyze')cancel();return cancel},[app])
  const put=(next:SpeechDraft)=>{
    cancel();listen();ready(undefined);set(next);focus(0);report('')
    drafts.set(key,next)
    if(drafts.size>10)drafts.delete(drafts.keys().next().value!)
  }
  const update=(delta:Partial<SpeechDraft>)=>{
    history.current.push(d)
    if(history.current.length>40)history.current.shift()
    redo.current=[]
    put({...d,...delta})
  }
  const change=(back:boolean)=>{
    const next=(back?history:redo).current.pop()
    if(next){(back?redo:history).current.push(d);put(next);show(0);pausing(0)}
  }
  const source=useMemo(()=>({id:a.id,sha:a.sha}),[a.id,a.sha])
  const request=useMemo(()=>({...source,cues,order,lead,tail,trimEnds,
    pauses:pauses.filter(v=>v.remove).map(({start,end})=>({start,end}))}),[source,d])
  useEffect(()=>{
    if(!editing||!cues.length&&!request.pauses.length)return
    let current=true
    const timer=setTimeout(()=>{
      void call<Plan>('studio.transcript',{op:'plan',...request}).then(value=>{if(current){ready(value);report('')}})
        .catch(e=>{if(current){report(e.message);ready(undefined)}})
    },140)
    return ()=>{current=false;clearTimeout(timer)}
  },[editing,request])
  const select=(i:number,on:boolean)=>{
    const next=[...order]
    if(on){
      const at=next.findIndex(k=>k>i)
      next.splice(at===-1?next.length:at,0,i)
    }else next.splice(places.get(i)!,1)
    update({order:next})
  }
  const move=(pos:number,step:number)=>{
    const next=[...order]
    next.splice(pos+step,0,next.splice(pos,1)[0])
    update({order:next})
    show(Math.floor((pos+step)/pageSize))
  }
  const correct=async(i:number)=>{
    const text=await deskAsk({title:'校正第 '+(i+1)+' 句',value:cues[i].text,accept:'应用'})
    if(text?.trim()&&text.trim()!==cues[i].text)update({cues:cues.map((c,n)=>n===i?{...c,text:text.trim()}:c)})
  }
  const importing=async()=>{
    const list=await act<Cue[]>('studio.importSubs')
    if(!list)return
    const next=prepare(list,a.duration)
    if(!next.length){toast('字幕与这段原片没有有效的时间交集。',true);return}
    if(JSON.stringify(next)!==JSON.stringify(list.map(({start,end,text})=>({start,end,text})))){
      if(!await deskAsk({title:'调整字幕时间',description:'会按起点排序、合并重叠句，并将范围限制在原片内。原有 '+list.length+' 句，调整后 '+next.length+' 句。',accept:'继续'}))return
    }
    update(fresh(next));filter('');show(0);pausing(0);edit(true)
  }
  const play=(span:Span)=>{listen();seek({...span});display()}
  const detect=async(gaps:boolean)=>{
    const token=++serial.current
    pending.current=true;wait('寻找停顿')
    try{
      const found=gaps?
        [0,...cues.map(c=>c.end)].map((start,i)=>({start,end:cues[i]?.start??a.duration})).filter(r=>r.end-r.start>=min):
        await call<Span[]>('studio.transcript',{...source,op:'scan',min,db})
      if(token!==serial.current)return
      pending.current=false
      update({pauses:found.map(p=>({...p,remove:false})),detector:(gaps?'字幕间隔':db+' dB')+' · ≥ '+min+' 毫秒'})
      pausing(0)
    }catch(e){if(token===serial.current)toast((e as Error).message,true)}
    finally{if(token===serial.current){pending.current=false;wait('')}}
  }
  const audition=async()=>{
    if(!plan)return
    const token=++serial.current
    pending.current=true;wait('合成试听');listen();seek(undefined)
    try{
      const clip=await call<{id:string}>('studio.transcript',{op:'audition',...request,at:plan.ranges[point].at})
      if(token===serial.current){listen(clip.id);display()}
    }catch(e){if(token===serial.current)toast((e as Error).message,true)}
    finally{if(token===serial.current){pending.current=false;wait('')}}
  }
  const create=async()=>{
    wait('保存工程');listen();seek(undefined)
    const f=await act<Film>('studio.transcript',{op:'create',...request})
    wait('')
    if(f){
      drafts.delete(key)
      film(f.id)
      toast('已创建文字粗剪。按 Ctrl+Z 可恢复完整原片和字幕。')
    }
  }
  const current=Math.min(page,Math.max(0,Math.ceil(rows.length/pageSize)-1))
  const pausePage=Math.min(pp,Math.max(0,Math.ceil(pauses.length/pageSize)-1))
  const cut=plan?.ranges[point]
  const saving=busy==='保存工程'
  return <section className="analysis-transcript">
    <div className="bar wrap speech-head">
      <div className="row small-gap"><b>{cues.length?cues.length+' 条字幕':'暂无字幕'}</b>
        <button className="link" onClick={importing} disabled={!!busy}><FileUp/>导入字幕</button>
        {!!cues.length&&<button className="link" onClick={()=>act('studio.saveSubs',{cues,format:'srt',name:'原片字幕'})}>保存 SRT</button>}</div>
      <button className="btn small tinted" onClick={()=>{edit(!editing);listen();cancel();filter('');show(0)}} disabled={saving}>
        <Scissors/>{editing?'浏览字幕':'按文字粗剪'}</button>
    </div>
    {!cues.length&&<p className="speech-hint">{info?.voice?'未识别到语音。':'可在左下角的分析参数中启用语音识别。'}也可导入 SRT、VTT 或 ASS，或直接按停顿剪辑。</p>}
    {!editing?<>{cues.slice(current*pageSize,(current+1)*pageSize).map((c,n)=>
      <button onClick={()=>play(c)} key={n}><time>{time(c.start)}</time><span>{c.text}</span></button>)}
      <Pager count={cues.length} page={current} show={show}/></>:<>
      <div className="speech-summary">
        <div className="bar wrap">
          <div className="row small-gap">
            <IconButton title="撤销选段" disabled={saving||!history.current.length} onClick={()=>change(true)}><Undo2/></IconButton>
            <IconButton title="重做选段" disabled={saving||!redo.current.length} onClick={()=>change(false)}><Redo2/></IconButton>
            {cues.length>0&&<b>保留 {order.length} / {cues.length} 句</b>}
            {plan&&<small>{plan.ranges.length} 段 · {time(plan.duration)} · 缩短 {time(plan.removed)}</small>}
          </div>
          <div className="row small-gap">
            {busy&&<button className="link" disabled={saving} onClick={cancel}><Spinner/>{busy}{!saving&&' · 取消'}</button>}
            <button className="btn small primary" disabled={!plan||!!busy} onClick={create}>创建粗剪工程</button>
          </div>
        </div>
        {!!error&&<p role="alert">{error}</p>}
        {cut&&plan&&<div className="row small-gap wrap speech-cut">
          <select aria-label="选择试听切点" value={point} onChange={e=>{focus(+e.target.value);listen()}}>
            {plan.ranges.map((r,i)=><option key={i} value={i}>{i?'切点 '+i:'片头'} · {time(r.at)}</option>)}
          </select><small>原片 {between(cut)}</small>
          <button className="link" disabled={!!busy} onClick={audition}><Play/>试听切点</button>
        </div>}
      </div>
      <fieldset disabled={saving} className="speech-editor">
        <div className="row small-gap wrap speech-numbers">
          <NumberBox label="句前保留" whole min={0} max={3000} step={20} unit="ms" value={lead} set={lead=>update({lead})}/>
          <NumberBox label="句后保留" whole min={0} max={3000} step={20} unit="ms" value={tail} set={tail=>update({tail})}/>
          {!!cues.length&&<Tick label="收紧片头片尾" value={trimEnds} set={trimEnds=>update({trimEnds})}/>}
        </div>
        <details className="speech-pauses" open={!cues.length||undefined}>
          <summary>检测和移除停顿　{d.detector&&<small>{d.detector}　勾选 {request.pauses.length} / {pauses.length} 段</small>}</summary>
          <div className="row small-gap wrap speech-numbers">
            <NumberBox label="最短停顿" whole min={100} max={60000} step={100} unit="ms" value={min} set={min=>update({min})}/>
            <NumberBox label="静音阈值" whole min={-80} max={-10} unit="dB" value={db} set={db=>update({db})}/>
            <button className="btn small" disabled={!!busy||!a.audio} onClick={()=>detect(false)}>检测静音</button>
            {!!cues.length&&<button className="btn small" disabled={!!busy} onClick={()=>detect(true)}>找字幕间隔</button>}
          </div>
          <small>只移除勾选的区间，保留字幕和前后留白。字幕间隔可能有人声，请先试听。重新检测会清空勾选。</small>
          {d.detector&&!pauses.length&&<p>没有符合条件的停顿</p>}
          {!!pauses.length&&<><div className="bar wrap">
            <button className="link" onClick={()=>update({pauses:pauses.map(p=>({...p,remove:request.pauses.length!==pauses.length}))})}>
              {request.pauses.length===pauses.length?'全部保留':'勾选全部停顿'}</button>
            <Pager count={pauses.length} page={pausePage} show={pausing}/></div>
            <div className="speech-scroll">{pauses.slice(pausePage*pageSize,(pausePage+1)*pageSize).map((p,n)=>
              <div className="row" key={n}><Tick label={'移除 '+time(p.end-p.start)} value={p.remove} set={remove=>update({pauses:pauses.map(q=>p===q?{...q,remove}:q)})}/>
                <button className="link" onClick={()=>play(p)}><Play/>{between(p)}</button></div>)}</div></>}
        </details>
        {!!cues.length&&<>
          <div className="row small-gap wrap"><label className="m-search grow"><Search/>
            <input aria-label="搜索转录稿" placeholder="搜索转录稿" value={query} onChange={e=>{filter(e.target.value);show(0)}}/></label>
            <button className="btn small" disabled={!query.trim()||!rows.length}
              onClick={()=>{update({order:ids.filter(matches)});filter('');show(0)}}>只留命中句{query.trim()?' · '+rows.length:''}</button>
            <button className="link" onClick={()=>{update({order:ids});filter('');show(0)}}>全部按原序</button>
            <button className="link" onClick={()=>{update({order:[]});show(0)}}>清空选句</button>
          </div>
          <div className="bar wrap"><small>勾选保留，按列表顺序拼接。点时间试听原句，点文字校正字幕。</small><Pager count={rows.length} page={current} show={show}/></div>
          {!rows.length&&<small>没有匹配句子</small>}
          <div className="speech-lines">{rows.slice(current*pageSize,(current+1)*pageSize).map(i=>{
            const c=cues[i],pos=places.get(i)
            return <div key={i} data-sentence={i} className={'row small-gap'+(pos===undefined?' excluded':'')}>
              <input type="checkbox" aria-label={'保留原句 '+(i+1)} checked={pos!==undefined} onChange={e=>select(i,e.target.checked)}/>
              <button className="speech-time" onClick={()=>play(c)} title={between(c)}><Play/><time>{time(c.start)}</time></button>
              <button className="grow speech-text" onClick={()=>correct(i)}>{c.text}</button>
              {pos!==undefined&&<><small>{pos+1}</small><IconButton title="上移一句" disabled={!pos||!!query} onClick={()=>move(pos,-1)}><ArrowUp/></IconButton>
                <IconButton title="下移一句" disabled={pos===order.length-1||!!query} onClick={()=>move(pos,1)}><ArrowDown/></IconButton></>}
            </div>
          })}</div>
        </>}
        <small>暂存本窗口最近 10 条素材的草稿。创建独立工程后，可用 Ctrl+Z 恢复完整原片和字幕。</small>
      </fieldset>
    </>}
  </section>
}
