import {useCallback,useEffect,useRef,useState} from 'react'
import {ArrowRight,ArrowUp,Check,ChevronRight,Clapperboard,Clock3,Film,History,Plus,SlidersHorizontal,Sparkles,Upload} from 'lucide-react'
import {activeState,phases,states,type Summary} from '../../../packages/workflow/model'
import {api,call,clock,date,desk,Empty,Spinner,Select,type EditPoint} from './common'
import {CreateProduction} from './production-form'
import {ProductionReview} from './production-review'

export type Launch={seq:number;id?:string;brief?:string;ids?:string[];resume?:EditPoint}
function useHistory(size:number,offset=0,project='*'){
  const {act,lib}=desk()
  const [history,update]=useState<Summary[]>([])
  useEffect(()=>{
    let mounted=true,version=0,timer=0
    const read=async()=>{
      const id=++version
      const result=await act<Summary[]>('video.list_productions',{limit:size,offset,project:project==='*'?undefined:project})
      if(mounted&&version===id&&result)update(result)
    }
    void read()
    const stop=api.listen(({event,data})=>{
      if(event!=='production'||!data?.id)return
      if(!offset&&project==='*'){
        version++
        update(rows=>[data,...rows.filter(p=>p.id!==data.id)].slice(0,size))
      }
      if(!timer)timer=window.setTimeout(()=>{timer=0;void read()},300)
    })
    return ()=>{mounted=false;clearTimeout(timer);stop()}
  },[size,offset,project,lib.id,act])
  return history
}

export function ProductionHome(){
  const {data,open,settings,project,produce,openLocal,toast}=desk()
  const [text,type]=useState(''),[sending,busy]=useState(false)
  const provider=data.models.profiles.find(m=>m.id===data.models.active)
  const recent=useHistory(3)
  const latest=recent.find(p=>activeState(p.state)||p.state==='review')??recent[0]
  const compose=()=>produce(undefined,text)
  const send=async()=>{
    if(sending)return
    if(!provider?.hasKey)return compose()
    if(!text.trim())return open('agent')
    if(data.chat.busy){toast('当前会话正在回复，请在 Agent 对话里追加要求。');return}
    busy(true)
    try{await call('pi.send',{text,project,mode:'prompt'});type('');open('agent')}
    catch(e){toast((e as Error).message,true)}
    finally{busy(false)}
  }
  return <section className="make-home" aria-label="视频制作">
    <div className="make-card">
      <div className="bar">
        <div className="row"><span className="make-logo"><Clapperboard/><Sparkles/></span><div>
          <h1>制作新视频</h1><p>从素材到成片，先看一版再决定。</p>
        </div></div>
        <button className="make-history" onClick={()=>open('produce')}><History/>制作记录</button>
      </div>
      <div className="make-composer">
        <textarea aria-label="视频制作要求" maxLength={2400} value={text} onChange={e=>type(e.target.value)}
          placeholder="用最近 10 条本地素材，剪一条 30 秒竖屏视频，保留原声。"
          onKeyDown={e=>{if(e.key==='Enter'&&!e.nativeEvent.isComposing&&!e.shiftKey){e.preventDefault();void send()}}}/>
        <div className="bar">
          <div className="row small-gap">
            <button className="make-action" onClick={()=>openLocal()}><Upload/>导入</button>
            {provider?.hasKey?<button className="make-action" onClick={compose}><SlidersHorizontal/>填参数</button>:
              <button className="make-action" onClick={()=>settings('model')}><Sparkles/>配置 Agent</button>}
          </div>
          <button className="btn primary" disabled={sending} onClick={send}>{sending?<Spinner/>:provider?.hasKey?<><Sparkles/>发给 Agent<ArrowUp/></>:<>设置制作参数<ArrowRight/></>}</button>
        </div>
      </div>
      {latest?<button className="make-recent" onClick={()=>produce(latest.id)}>
        {activeState(latest.state)?<Spinner/>:latest.state==='done'?<Check/>:<Film/>}
        <strong className="ellipsis">{latest.name}</strong><span>{activeState(latest.state)?phases[latest.phase]+' '+latest.progress+'%':states[latest.state]}</span><ChevronRight/>
      </button>:<div className="make-hint">{provider?.hasKey?'当前模型 · '+provider.label+' / '+provider.selected:'离线可填写时长、画幅和分镜。对话制作需配置模型。'}</div>}
    </div>
  </section>
}

export function ProductionWindow({start}:{start:Launch}){
  const {lib}=desk()
  const size=40
  const [page,goPage]=useState(0)
  const [filter,setFilter]=useState('*')
  const history=useHistory(size+1,page*size,filter)
  useEffect(()=>{
    if(filter&&filter!=='*'&&!lib.projects.some(p=>p.id===filter)){setFilter('*');goPage(0)}
  },[lib.projects,filter])
  const [current,select]=useState<string|undefined>(start.id)
  const [version,newForm]=useState(0)
  const initial=useRef(start)
  const go=useCallback((id:string)=>select(id),[])
  useEffect(()=>{
    initial.current=start
    select(start.id)
    newForm(n=>n+1)
  },[start.seq])
  const fresh=()=>{
    initial.current={seq:0};select(undefined);newForm(n=>n+1)
  }
  return <section className="production-shell">
    <aside className="production-rail col">
      <button className="btn primary" onClick={fresh}><Plus/>新建制作</button>
      <div className="production-title"><History/>制作记录</div>
      <Select label="筛选制作项目" value={filter} change={project=>{setFilter(project);goPage(0)}}>
        <option value="*">全部项目</option><option value="">未分项目</option>
        {lib.projects.map(p=><option value={p.id} key={p.id}>{p.name}</option>)}
      </Select>
      <div className="scroll grow production-rows" key={page+filter}>
        {history.slice(0,size).map(p=><button key={p.id} data-production={p.id} className={current===p.id?'current':''} onClick={()=>select(p.id)}>
          <span className="row"><i className={'pd-dot '+p.state}/><strong className="ellipsis grow">{p.name}</strong></span>
          <span className="pd-status"><span>{activeState(p.state)?phases[p.phase]+' '+p.progress+'%':states[p.state]}</span>
            <span>{clock(p.duration??p.target)}</span></span>
          <small>{date(p.created,true)}</small>
        </button>)}
        {!history.length&&<Empty icon={<Clock3/>} title="还没有记录" info="开始制作后，可以随时回来查看。"/>}
      </div>
      {(page>0||history.length>size)&&<div className="bar">
        <button className="link" disabled={!page} onClick={()=>goPage(n=>n-1)}>上一页</button>
        <small>{page+1}</small>
        <button className="link" disabled={history.length<=size} onClick={()=>goPage(n=>n+1)}>下一页</button>
      </div>}
    </aside>
    {current?<ProductionReview key={current} id={current} resume={start.id===current?start.resume:undefined}/>:<CreateProduction key={version} start={initial.current} started={go}/>}
  </section>
}
