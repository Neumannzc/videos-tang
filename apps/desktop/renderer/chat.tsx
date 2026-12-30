import {useEffect,useMemo,useRef,useState} from 'react'
import {ArrowDownToLine,ArrowUp,ArrowUpRight,Check,CheckCheck,Clapperboard,Clock3,
  LibraryBig,MessageSquare,PanelLeft,Plus,Search,Settings,ShieldCheck,SlidersHorizontal,Sparkles,Square,Trash2} from 'lucide-react'
import {clock,desk,date,IconButton,Notice,num,ProjectPicker,Select,Spinner,call,type Candidate,type ChatItem,type Job} from './common'
import {JobRow} from './download'
import {states,type State} from '../../../packages/workflow/model'
import {duplicateCreation,submittedProductions,textToolNotice} from './chat-message'

function approvalLine(line:string){
  return line.replace(/^当前状态 · (\w+) · /,(part,state:string)=>
    Object.hasOwn(states,state)?'当前状态 · '+states[state as State]+' · ':part)
}

function AssistantText({text,streaming,submitted}:{text:string;streaming:boolean;submitted?:string}){
  const notice=useMemo(()=>streaming?undefined:textToolNotice(text,submitted),[text,streaming,submitted])
  return <div className="selectable">{notice?<div className="text-tool-notice">
    {notice}<details><summary>查看模型原文</summary><div>{text}</div></details>
  </div>:text}</div>
}

function ResultList({list,idx,local}:{list:Candidate[];idx:number;local:boolean}){
  const {act,project,view,lib}=desk()
  const [checked,tick]=useState<number[]>([])
  const [category,cat]=useState('助手收集')
  const select=(i:number)=>tick(checked.includes(i)?checked.filter(n=>i!==n):[...checked,i])
  const items=list.map(r=>lib.assets.find(a=>!a.missing&&!a.trashed&&(a.id===r.local||!local&&a.bvid===r.bvid&&a.page===r.page)))
  const available=list.map((_,i)=>i).filter(i=>!items[i])
  const collect=async(numbers:number[])=>{
    const result=await act('pi.collect',{index:idx,numbers,category,project})
    if(result)tick([])
  }
  return <div className="result-list">
    {list.map((r,i)=><div className="candidate row" key={i}>
      {!local&&<input aria-label={'选择第 '+(i+1)+' 条'} type="checkbox" disabled={!!items[i]} checked={!items[i]&&checked.includes(i)} onChange={()=>select(i)}/>}
      <span className="item-number">{i+1}</span>
      <div className="candidate-text grow">
        <strong className="clamp">{r.title}</strong><small>{[r.author,date(r.published),r.views?num(r.views)+' 播放':''].filter(Boolean).join(' · ')}</small>
        <div className="row small-gap">
          {r.bvid&&<small>{r.bvid} · P{r.page}</small>}
          {r.url&&<button className="link" onClick={()=>act('external',{url:r.url})}>来源<ArrowUpRight/></button>}
        </div>
      </div>
      {items[i]?<button className="btn small" onClick={()=>view(items[i])}><Check/>已入库</button>:
       local?<small>已移除</small>:<button className="btn small tinted" onClick={()=>collect([i])}><ArrowDownToLine/>入库</button>}
    </div>)}
    {!local&&!!available.length&&<footer className="row wrap small-gap">
      <button className="link" onClick={()=>tick(checked.length===available.length?[]:available)}>{checked.length===available.length?'取消全选':'全选未入库'}</button>
      <input aria-label="Agent 下载分类" placeholder="下载分类" value={category} onChange={e=>cat(e.target.value)} className="grow"/>
      <button className="btn primary small" disabled={!checked.some(n=>available.includes(n))} onClick={()=>collect(checked.filter(n=>available.includes(n)))}>下载选中 {checked.filter(n=>available.includes(n)).length} 条</button>
    </footer>}
  </div>
}
function Message({m,idx,submitted}:{m:ChatItem;idx:number;submitted?:string}){
  const {lib,film,analyze,produce,data:{chat}}=desk()
  const current=idx===chat.messages.length-1
  if(m.role==='user')return <div className="user-message selectable"><div>{m.text}</div></div>
  if(submitted&&duplicateCreation(m,submitted))return <article className="tool-message duplicate-creation">
    <div className="tool-title row" title={m.text}><ShieldCheck/>已拦截重复请求，保留原制作任务。</div>
    <button className="btn small tinted" onClick={()=>produce(submitted)}><Clapperboard/>查看已提交的制作</button>
  </article>
  if(m.role==='error')return <Notice>{m.text}</Notice>
  const tasks=m.jobs?.map(id=>lib.jobs.find(j=>j.id===id)).filter(Boolean) as Job[]|undefined
  const pending=m.text==='正在处理'||m.text.endsWith('…')
  const waiting=current&&pending&&!!chat.approval
  if(m.role==='tool')return <article className="tool-message">
    <div className="tool-title row">{waiting?<Clock3/>:pending?<Spinner/>:m.results?<Search/>:<CheckCheck/>}
      {waiting?'等待你确认':m.text}</div>
    {!!m.results?.length&&<ResultList list={m.results} idx={idx} local={m.tool==='library_search'}/>}
    {!!m.hits?.length&&<div className="result-list">{m.hits.map((v,n)=><div key={n} className="candidate row">
      <span className="item-number">{n+1}</span><div className="candidate-text grow">
        <strong className="clamp">{v.title}</strong><small>{v.label}　{clock(v.start,true)} – {clock(v.end,true)}</small>
      </div>
      <button className="btn small" onClick={()=>analyze(v.asset,{start:v.start,end:v.end})}>查看镜头</button>
    </div>)}</div>}
    {m.production&&<button className="btn small tinted" onClick={()=>produce(m.production)}><Clapperboard/>查看制作与审片</button>}
    {m.film&&<button className="btn small tinted" onClick={()=>film(m.film)}><Clapperboard/>打开粗剪工程</button>}
    {tasks?.map(j=><JobRow job={j} key={j.id} compact/>)}
  </article>
  return <div className="ai-message"><span className="ai-avatar"><Sparkles fill="currentColor"/></span>
    <AssistantText text={m.text} streaming={current&&chat.streaming} submitted={submitted}/></div>
}
export function Chat(){
  const {data,act,ask,settings,project,toast,produce}=desk()
  const {chat,models,env}=data
  const provider=models.profiles.find(t=>t.id===models.active)!
  const [text,setText]=useState('')
  const [showSide,setSide]=useState(true)
  const [mode,setMode]=useState('followUp')
  const [sending,setSending]=useState(false)
  const transcript=useRef<HTMLDivElement>(null)
  const entry=useRef<HTMLTextAreaElement>(null)
  const stuck=useRef(true)
  const last=chat.messages.at(-1)
  const submitted=useMemo(()=>submittedProductions(chat.messages),[chat.messages])
  useEffect(()=>{
    if(transcript.current&&(stuck.current||last?.role==='user'||chat.approval)){
      transcript.current.scrollTop=transcript.current.scrollHeight
    }
  },[last?.text,chat.messages.length,chat.busy,chat.approval,chat.current])
  useEffect(()=>{stuck.current=true;entry.current?.focus()},[chat.current])
  const send=async()=>{
    if(!text.trim()||sending)return
    if(!provider.hasKey){settings('model');return}
    setSending(true)
    try{
      await call('pi.send',{text,project,mode:chat.busy?mode:'prompt'})
      setText('');entry.current?.focus();stuck.current=true
    }catch(e){toast((e as Error).message,true)}
    finally{setSending(false)}
  }
  const selectSession=async(op:string,id?:string)=>{
    if(op==='delete'&&!await ask({title:'删除会话',description:'会话文字和工具记录将从此设备移除。已提交的任务和文件会保留。',danger:true,accept:'删除会话'}))return
    stuck.current=true
    await act('pi.select',{op,id})
  }
  const current=chat.history.find(i=>i.id===chat.current)
  const approval=chat.approval
  return <div className="chat-layout">
    {showSide&&<aside className="chat-side col">
      <button className="btn new-dialog" disabled={chat.busy} onClick={()=>selectSession('new')}><Plus/>新建对话</button>
      <h4>历史会话</h4>
      {!!chat.damaged&&<small className="chat-hint">已跳过 {chat.damaged} 条异常会话，原记录仍在工作区。</small>}
      <div className="scroll grow">
        {chat.history.map(h=><div key={h.id} className={'session-row '+(h.id===chat.current?'selected':'')}>
          <button disabled={chat.busy} onClick={()=>selectSession('open',h.id)} title={h.title}>
            <MessageSquare/><div className="grow"><span className="ellipsis">{h.title}</span><small>{date(h.updated,true).slice(5)}</small></div>
          </button>
          <IconButton disabled={chat.busy} title="删除此会话" onClick={()=>selectSession('delete',h.id)}><Trash2/></IconButton>
        </div>)}
        {!chat.history.length&&<small className="chat-hint">在这里继续之前的对话</small>}
      </div>
      <button className="platform-pill" onClick={()=>settings('platform')}><span className={'status-dot '+(env.bili?'ok':'')}/>B 站 · {env.bili?'已启用':'待接入'}<Settings className="spacer"/></button>
    </aside>}
    <div className="chat-main grow col">
      <div className="chat-toolbar row">
        <IconButton title="切换历史会话" onClick={()=>setSide(!showSide)}><PanelLeft/></IconButton>
        <Select label="选择对话模型" disabled={chat.busy} value={provider.id+'#'+provider.selected} change={v=>{
          const [id,model]=v.split('#')
          void act('models',{action:'select',id,model},'下轮使用 '+model)
        }}>
          {models.profiles.map(p=><optgroup key={p.id} label={p.label}>{p.models.map(m=><option key={m} value={p.id+'#'+m}>{m}</option>)}</optgroup>)}
        </Select>
        <span className="chat-provider ellipsis">{provider.label}</span>
        <div className="spacer"/>
        <ProjectPicker/>
        <IconButton title="设置模型服务" onClick={()=>settings('model')}><SlidersHorizontal/></IconButton>
      </div>
      <div className="transcript scroll grow" ref={transcript} onScroll={e=>{const el=e.currentTarget;stuck.current=el.scrollHeight-el.scrollTop-el.clientHeight<110}}>
        {!chat.messages.length?<div className="chat-welcome">
          <span className="ai-avatar"><Sparkles fill="currentColor"/></span>
          <h1>想剪一条什么视频？</h1>
          <p>说清素材范围、镜头顺序和时长。制作前可以核对方案。</p>
          <div className="prompt-list">
            {[
              ['在 B 站找近 7 天发布的城市夜景，按最新排序，先看 5 条',Search],
              ['用最近 10 条本地素材剪一支 30 秒竖屏短片，先给我审片',Clapperboard],
              ['查一下我的本地素材库里有哪些空镜',LibraryBig],
              ['用本地素材库的城市夜景剪一段 30 秒竖屏视频，选 8 个镜头，去原声，加淡入淡出',Sparkles]
            ].map(([prompt,Glyph])=><button key={String(prompt)} onClick={()=>{setText(String(prompt));entry.current?.focus()}}><Glyph/><span>{String(prompt)}</span><ArrowUpRight className="spacer"/></button>)}
          </div>
          <button className="link" onClick={()=>produce()}>手动填写制作要求<ArrowUpRight/></button>
          {!env.bili&&<button className="link" onClick={()=>settings('platform')}>初始化 B 站查询工具<ArrowUpRight/></button>}
        </div>:<div className="chat-stream" key={chat.current}>
          {chat.messages.map((m,i)=><Message key={i} idx={i} m={m} submitted={submitted[i]}/>)}
          {chat.busy&&!approval&&last?.role!=='assistant'&&!(last?.role==='tool'&&last.text==='正在处理')&&<div className="row typing"><Spinner/>正在处理</div>}
        </div>}
      </div>
      {approval&&<div className="approve-download"><h4>{approval.action?approval.action+' · '+approval.category:approval.draft?'创建工程 · '+approval.category:'确认下载 '+approval.links.length+' 条到「'+approval.category+'」'}</h4><p className="selectable scroll">{approval.links.map((link,i)=><span key={i}>{approval.titles[i]&&approval.titles[i]+' · '}{approval.action?approvalLine(link):link}<br/></span>)}</p>
        <div className="row end"><button className="btn small" onClick={()=>act('pi.approve',{token:approval.token,allow:false})}>拒绝</button>
          <button className="btn small primary" onClick={()=>act('pi.approve',{token:approval.token,allow:true})}>{approval.action||(approval.draft?'确认创建工程':'确认下载')}</button></div>
      </div>}
      <footer className="composer-area">
        {!!chat.pending.length&&<p className="ellipsis pending">等待发送 · {chat.pending.join(' / ')}</p>}
        {models.problem?<div className="bar tip">{models.problem}<button className="link" onClick={()=>settings('model')}>检查配置</button></div>:current?.archivedSource?<div className="bar tip">旧版会话只读，原授权已失效。<button className="link" onClick={()=>act('pi.select',{op:'new'})}>新建会话</button></div>:!provider.hasKey?<div className="bar tip"><span>请先配置 {provider.label} 的服务密钥</span><button className="link" onClick={()=>settings('model')}>配置模型<ArrowUpRight/></button></div>:
        !models.available?<div className="bar tip"><span>工作区助手尚未连接</span><button className="link" onClick={()=>act('pi.start')}>立即连接</button></div>:
        current&&(current.model!==provider.selected||current.profile!==provider.id)?<p className="tip">下一轮将通过 {provider.label} · {provider.selected} 继续本会话。</p>:null}
        <div className="composer">
          <textarea ref={entry} disabled={!!current?.archivedSource||!!models.problem} value={text} aria-label="输入消息" maxLength={12000} onChange={e=>setText(e.target.value)} placeholder="描述视频、搜索素材，或调整上次的镜头…" onKeyDown={e=>{
            if(e.key==='Enter'&&!e.shiftKey&&!e.nativeEvent.isComposing){e.preventDefault();void send()}
          }}/>
          <div className="bar">
            {chat.busy?<Select label="发送方式" value={mode} change={setMode}>
              <option value="followUp">排队追问</option><option value="steer">追加指令</option>
            </Select>:<small>Enter 发送 · Shift + Enter 换行</small>}
            <div className="row small-gap">
              {chat.busy&&<button className="btn small" onClick={()=>act('pi.stop')}><Square fill="currentColor"/>停止回复</button>}
              <button className="send-message" title={chat.busy?'加入队列':'发送'} disabled={!!current?.archivedSource||!text.trim()||sending||chat.busy&&!chat.streaming} onClick={send}><ArrowUp/></button>
            </div>
          </div>
        </div>
        <small className="privacy">{chat.busy?'停止回复不会取消已提交的下载。可在任务中心单独取消。':'仅发送对话与工具摘要，视频和平台凭据保留在本机。'}</small>
      </footer>
    </div>
  </div>
}
