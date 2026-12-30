import {useCallback,useEffect,useRef,useState} from 'react'
import {AlertCircle,ArrowRight,Check,CheckCircle2,ChevronDown,Clapperboard,FileJson2,Film,FolderOpen,
  LockKeyhole,LockKeyholeOpen,Pause,Play,Plus,RefreshCw,RotateCcw,Square,Video} from 'lucide-react'
import {activeState,phases,states,succeeded,type Choice,type ControlVideo,type Decision,type Detail,type EditVideo} from '../../../packages/workflow/model'
import {api,bytes,clock,desk,Empty,IconButton,mediaUrl,Notice,pic,Player,running,Spinner,type EditPoint} from './common'
import {Evidence,QualityList,RevisionList,useComparison,useReviewPlayer} from './review-tools'
import {MaterialPicker} from './production-form'
import {flushStudio} from './studio/saving'

function Progress({p}:{p:Detail}){
  const {lib}=desk()
  const tasks=lib.jobs.filter(j=>j.workflow===p.id&&j.state==='running')
  const current=tasks.find(j=>j.kind==='render')
  const checking=current?.stage.includes('检查解码')
  const at=checking?4:['collect','analyze','select','draft','preview','review','export','verify','done'].indexOf(p.phase)
  const pos=checking?4:at<2?at:at<4?2:at<6?3:4
  const n=current?p.progress+Math.floor(current.progress*(p.phase==='preview'?18:100-p.progress)/100):p.progress
  return <div className="pd-progress">
    <div className="pd-phases">{['收集','分析','编排','审片','交付'].map((name,i)=><span key={name}
      className={p.state==='done'||i<pos?'completed':i===pos?'ongoing':''}>
      <b>{i<pos||p.state==='done'?<Check/>:i+1}</b>{name}
    </span>)}</div>
    <progress value={n} max={100}/>
    <div className="bar"><span className="ellipsis">{tasks.length?tasks.map(j=>j.stage+' '+j.progress+'%').join(' · '):
      activeState(p.state)?phases[p.phase]:states[p.state]}</span><small>{n}%</small></div>
  </div>
}

function SourceStatus({p}:{p:Detail}){
  const done=p.sources.filter(s=>succeeded(s.analysis)).length
  const failed=p.sources.filter(s=>s.download?.state==='error'||s.analysis.state==='error').length
  return <details className="pd-sources" open={p.state==='failed'||!p.film}>
    <summary>素材明细　{done} / {p.sources.length}{failed?' · '+failed+' 条异常':''}<ChevronDown/></summary>
    {p.spec.maxDownloads>0&&<p className="pd-note">已占用补采额度 {p.sources.filter(s=>s.kind==='fill'&&!s.reusedLocal).length} / {p.spec.maxDownloads} 条</p>}
    {p.sources.map((s,n)=><div className="pd-source" key={n}>
      {succeeded(s.analysis)?<CheckCircle2/>:s.analysis.state==='error'||s.download?.state==='error'?<AlertCircle/>:
        activeState(p.state)?<Spinner/>:<Film/>}
      <div className="grow">
        <strong className="ellipsis" title={s.link||s.title}>{s.asset&&s.asset===p.spec.firstAsset?'开头必用 · ':s.asset&&p.spec.requiredIds?.includes(s.asset)||s.link&&p.spec.requiredLinks?.includes(s.link)?'必用 · ':''}{s.title||s.link||'本地素材'}</strong>
        <small className="selectable">{s.analysis.message||s.download?.message||(s.kind==='fill'?'补充 · '+s.query:s.kind==='local'?'本地素材':'指定作品')}</small>
      </div>
    </div>)}
  </details>
}
function Shot({d,n,disabled,seek,change,audition,feedback,frame,edit}:{edit?:()=>void;audition:()=>void;feedback:(vote:EditVideo['vote'])=>void;frame?:number;d:Decision;n:number;disabled:boolean;seek:()=>void;change:(d:Decision,shot?:Choice)=>void}){
  const [expand,show]=useState(false)
  const {analyze}=desk()
  const end=d.sourceOut??d.offset+d.length
  const entry=d.reverse&&!d.freeze?Math.max(d.offset,Math.ceil(end)-1):d.offset
  return <article className="pd-shot" data-clip={d.clip}>
    <div className="row">
      <button onClick={seek} className="pd-seek" title={'跳至第 '+n+' 段'}>
        <img src={pic(d.chosen.asset,entry)} alt="" loading="lazy"/><span>{String(n).padStart(2,'0')}</span><Play/>
      </button>
      <div className="grow">
        <strong className="ellipsis" title={d.chosen.title}>{d.query||d.chosen.label} · {d.chosen.title}</strong>
        <small>{clock(d.start,true)}　{(d.length/1000).toFixed(2)} 秒</small>
        {d.reason&&<small title={d.rejected?.map(x=>x.reason).join('、')}>{d.reason}{d.rejected?.length?' · 排除 '+d.rejected.length+' 段':''}{d.captionReview?.length?' · 字幕需复核':''}</small>}
        <button className="link" onClick={()=>analyze(d.chosen.asset,{start:d.offset,end})}>原片 {clock(d.offset,true)}{d.freeze?' · 定格':' – '+clock(end,true)+(d.reverse?' · 倒放':'')}</button>
      </div>
      <IconButton disabled={disabled} title={(d.locked?'解锁':'锁定')+'第 '+n+' 段'} active={d.locked} onClick={()=>change(d)}>
        {d.locked?<LockKeyhole/>:<LockKeyholeOpen/>}
      </IconButton>
      <button className="btn small" disabled={disabled||d.locked||!d.alternatives.length} aria-expanded={expand} onClick={()=>show(!expand)}>
        备选 {d.alternatives.length}
      </button>
    </div>
    <Evidence hit={d.chosen} query={d.query}/>
    <div className="pd-votes row">
      <button className="link" onClick={audition}><Play/>回看切点</button>
      {edit&&<button className="link pd-to-edit" onClick={edit}>去精剪</button>}
      {frame!==undefined&&<small>第 {frame} 帧出镜</small>}
      <div className="grow"/>
      <button className="btn small flat" disabled={disabled} aria-pressed={d.feedback==='keep'} onClick={()=>feedback(d.feedback==='keep'?'clear':'keep')}>{d.feedback==='keep'?'已接受':'接受'}</button>
      <button className="btn small flat" disabled={disabled||d.locked&&d.feedback!=='reject'} aria-pressed={d.feedback==='reject'}
        onClick={()=>{feedback(d.feedback==='reject'?'clear':'reject');if(d.feedback!=='reject')show(true)}}>{d.feedback==='reject'?'撤销待替换':'待替换'}</button>
    </div>
    {expand&&!disabled&&!d.locked&&<div className="pd-alternatives">
      {d.alternatives.map(h=><div className="row" key={h.id}>
        <img src={pic(h.asset,h.start)} alt="" loading="lazy"/>
        <div className="grow"><strong className="ellipsis">{h.title}</strong>
          <small>{h.label} · {((h.end-h.start)/1000).toFixed(1)} 秒</small>
          {d.query&&<Evidence hit={h} query={d.query}/>}
          {h.usedIn&&<small className="pd-gaps">已用于 {h.usedIn.join('、')} 等 {h.useCount} 个工程</small>}</div>
        <button className="btn small tinted" onClick={()=>change(d,h)}>替换</button>
      </div>)}
    </div>}
  </article>
}

export function ProductionReview({id,resume}:{id:string;resume?:EditPoint}){
  const {act,app,lib,ask,toast,film,produce}=desk()
  const [p,show]=useState<Detail>(),[busy,pending]=useState(false),[error,warn]=useState(false)
  const [supplement,add]=useState(false),[ids,pick]=useState<string[]>([])
  const [failed,playerError]=useState('')
  const [reuse,setReuse]=useState(false)
  useEffect(()=>setReuse(false),[id,p?.revision])
  const {version,select}=useComparison(p)
  const artifact=p?.output??p?.preview
  const {video,media,previous,seek,tick,ready,finish}=useReviewPlayer(artifact,version)
  const request=useRef(0)
  const applied=useRef<EditPoint|undefined>(undefined)
  const inspect=useRef<HTMLDivElement>(null)
  useEffect(()=>{
    if(!resume||applied.current===resume||app!=='produce'||!p||p.state!=='review'||!artifact||
      artifact.revision!==resume.revision||p.currentRevision!==resume.revision||p.film!==resume.film)return
    applied.current=resume
    const shot=p.decisions.find(d=>d.clip===resume.clip)
    if(resume.clip&&(!shot||resume.asset&&shot.chosen.asset!==resume.asset)){
      toast('原镜头已变化，请重新定位。',true);return
    }
    seek(resume.at)
    const section=inspect.current
    const card=resume.clip&&section?.querySelector<HTMLElement>('[data-clip="'+resume.clip+'"]')
    card&&card.scrollIntoView({block:'nearest'})
  },[app,p,artifact,resume])
  const load=useCallback(async()=>{
    const ticket=++request.current
    const v=await act<Detail>('video.production_status',{id})
    if(ticket===request.current){show(v);warn(!v)}
  },[id,act])
  useEffect(()=>{
    if(app!=='produce')return
    let timer=0
    void load()
    const stop=api.listen(({event,data})=>{
      if(event==='production'&&data.id===id||event==='films'||event==='refresh'){
        clearTimeout(timer);timer=window.setTimeout(load,60)
      }
    })
    return ()=>{stop();clearTimeout(timer);request.current++}
  },[app,load,id])
  if(!p)return <div className="grow"><Empty title={error?'制作记录暂时无法打开':'正在读取制作记录'} icon={error?<AlertCircle/>:<Spinner/>}>
    {error&&<button className="btn" onClick={load}>重新加载</button>}</Empty></div>
  const runningNow=activeState(p.state),stale=p.currentRevision!==p.revision&&!!p.film
  const review=p.state==='review'
  const edit=p.film&&review&&!stale&&!busy&&!previous&&p.revision&&artifact?.revision===p.revision?
    async (at:number,item?:string,clip?:string)=>{
      if(!await flushStudio()){toast('请先保存专业剪辑中的改动。',true);return}
      const ref=p.decisions.find(d=>d.clip===(clip||item))
      film(p.film,undefined,{film:p.film!,production:id,revision:p.revision!,at,item,clip:ref?.clip,asset:ref?.chosen.asset})
    }:undefined
  const rejected=p.decisions.filter(d=>d.feedback==='reject').length
  const run=async(method:'edit_video'|'control_video',a:EditVideo|ControlVideo)=>{
    if(busy)return
    pending(true)
    try{
      if(p.film&&['replace','lock','unlock','check_caption','uncheck_caption','expect','unexpect','feedback','approve','refresh','supplement'].includes(a.action)&&!await flushStudio()){
        toast('专业剪辑里有未保存的内容，请先处理。',true);return
      }
      const r=await act(`video.${method}`,a)
      if(r){add(false);pick([]);playerError('')}
      await load()
    }finally{pending(false)}
  }
  const control=async(action:ControlVideo['action'])=>{
    if(action==='accept_short'&&!await ask({title:'接受短版',description:'仅放宽时长和镜头总数，仍保留必用素材及原有下载上限。'+(p.spec.delivery==='export'?'按原授权直接交付短版。':'生成短版供审片。'),accept:'生成短版'}))return
    if(action==='cancel'&&!await ask({title:'取消本次制作',description:'已入库的素材和已有工程会保留。取消后不能继续这次任务。',danger:true,accept:'取消制作'}))return
    if(action==='approve'&&!await ask({title:'确认导出 v'+p.revision,description:p.spec.name+' · '+p.spec.resolution+'p · H.264。成片和来源表将保存到 exports。'+(reuse?'复用已核验的成片画面并重新混音。':''),accept:'确认导出'}))return
    await run('control_video',{id,action,revision:action==='refresh'?p.currentRevision:p.revision,ids:action==='supplement'?ids:undefined,reuse:action==='approve'?reuse:undefined})
  }
  const change=async(d:Decision,h?:Choice)=>{
    const reuse=h?.usedIn?'已开启跳过已用素材。「'+h.title+'」已用于 '+h.usedIn.join('、')+' 等 '+h.useCount+' 个工程。仅为本次替换允许复用。\n':''
    if(h&&!await ask({title:reuse?'允许复用已用素材':'替换这个镜头',description:reuse+'改用「'+h.title+'」，保留原时长、转场和已有字幕，并重新生成审片。',accept:reuse?'允许复用并替换':'确认替换'}))return
    await run('edit_video',{id,clip:d.clip,revision:p.revision!,action:h?'replace':d.locked?'unlock':'lock',shot:h?.id,reuseKey:h?.reuseKey})
  }
  const reveal=(kind:string)=>act('reveal',{production:id,kind})
  const count=lib.jobs.filter(j=>running(j)&&j.workflow===id).length
  return <div className="pd-review col">
    <header className="bar">
      <div className="grow"><h2 className="ellipsis">{p.spec.name}</h2>
        <small>{p.spec.ratio}　{clock(p.duration??p.spec.seconds*1000)}　{p.revision?'工程 v'+p.revision:'第 '+p.attempts+' 次执行'}</small>
      </div>
      <div className="row">
        {p.film&&<button className="btn" onClick={()=>film(p.film)}><Clapperboard/>打开工程</button>}
        <button className="btn" onClick={()=>produce(undefined,undefined,p.sources.flatMap(s=>s.asset&&succeeded(s.analysis)?[s.asset]:[]))}><Plus/>用这些素材新建</button>
      </div>
    </header>
    <div className="pd-review-grid grow">
      <div className="pd-screen col">
        <div className="pd-player grow">
          {artifact&&media&&app==='produce'&&failed!==media?
            <Player key={media} ref={video} data-source={media} controls playsInline preload="metadata" src={mediaUrl(media)} onError={()=>playerError(media)}
              onLoadedMetadata={ready} onTimeUpdate={tick} onEnded={finish}/>:
            <Empty icon={runningNow?<Spinner/>:p.state==='failed'?<AlertCircle/>:<Video/>}
              title={failed&&failed===media?'预览文件不可用':runningNow?phases[p.phase]:states[p.state]}
              info={runningNow?(count?count+' 个执行任务':'正在准备，可切换窗口继续工作'):p.error}/>}
        </div>
        <div className="pd-publish">
          {previous?<div className="bar"><strong>正在对比 · 审片 v{version?.revision}</strong>
            <button className="btn small" onClick={()=>seek((video.current?.currentTime||0)*1000)}>返回本版</button></div>:
          artifact&&<div className="bar"><span>{p.output?'成片':'审片'} v{artifact.revision} · {artifact.media.width} × {artifact.media.height} · {bytes(artifact.bytes)}</span>
            <button className="link" onClick={()=>reveal(artifact.kind)}><FolderOpen/>定位文件</button></div>}
          <Progress p={p}/>
        </div>
      </div>
      <div className="pd-inspect scroll" ref={inspect}>
        {p.error&&<Notice>{p.error}</Notice>}
        {artifact?.visibility?.issues.map((issue,index)=><Notice key={index}>{issue.message} <button className="link" onClick={()=>seek(issue.start)}>定位</button>
          {edit&&<button className="link pd-to-edit" onClick={()=>edit(issue.start,issue.clip)}>去精剪</button>}</Notice>)}
        {!!p.gaps.length&&<p className="pd-gaps">素材缺口 · {p.gaps.join('、')}</p>}
        {!!p.shortfallMs&&!p.film&&<p className="pd-gaps">还缺 {(p.shortfallMs/1000).toFixed(2)} 秒可用画面</p>}
        {p.notes.map((s,i)=><p className="pd-note" key={i}>{s}</p>)}
        {stale&&<Notice>工程已更新到 v{p.currentRevision}。{p.state==='done'?'当前成片仍对应交付版本。':'请刷新审片再操作。'}</Notice>}
        {version&&p.revision&&<RevisionList version={version} current={p.revision} select={select} seek={seek}/>}
        {artifact&&!artifact.quality&&<p className="pd-note">旧版文件没有完整质检记录。{review?'点“刷新审片”可补检，也可在交付时检查成片。':'请核对已有文件和来源表。'}</p>}
        {artifact?.quality&&<QualityList quality={artifact.quality} marks={p.expectedIssues} seek={seek} disabled={busy||!review||stale} edit={edit}
          mark={(issue,flag)=>run('edit_video',{id,clip:'',revision:p.revision!,action:flag?'expect':'unexpect',issue})}/>}
        {!!rejected&&<Notice>{rejected} 段待替换。请选用备选、接受现有镜头或撤销待替换。</Notice>}
        {!!p.captionChecks?.length&&<details className="pd-sources" open={!!p.captionReview?.length}>
          <summary>字幕复核 · 待核对 {p.captionReview?.length||0} / {p.captionChecks.length}<ChevronDown/></summary>
          {p.captionChecks.map(c=><div key={c.id} className="pd-source">
            <button className="link grow ellipsis" title={c.text} onClick={()=>seek(c.start)}>{clock(c.start,true)}　{c.text}</button>
            {edit&&<button className="link pd-to-edit" onClick={()=>edit(c.start,c.id,c.clip)}>去精剪</button>}
            <button className="btn small" disabled={!review||stale||busy} onClick={()=>run('edit_video',{id,revision:p.revision!,action:c.checked?'uncheck_caption':'check_caption',clip:c.clip,caption:c.id})}>{c.checked?'撤销核对':'已核对'}</button>
          </div>)}
        </details>}
        {!!p.decisions.length&&<h3>镜头清单 <small>{p.decisions.length} 段</small></h3>}
        {p.decisions.map((d,n)=><Shot key={d.clip+':'+d.chosen.id} d={d} n={n+1} disabled={busy||!review||stale} seek={()=>seek(d.start)} change={change}
          edit={edit?()=>edit(d.start,d.clip):undefined}
          frame={artifact?.stats?.firstVisibleFrames?.[d.clip]} audition={()=>seek(d.start,true)}
          feedback={vote=>run('edit_video',{id,revision:p.revision!,clip:d.clip,action:'feedback',vote})}/>)}
        <div className="pd-log">
        {p.changes.length>0&&<details className="pd-changes"><summary>{p.changes.at(-1)}</summary>
          {p.changes.slice(0,-1).reverse().map((v,k)=><p key={k}>{v}</p>)}</details>}
        {!!p.preview?.stats?.hits&&<p className="pd-note">本版审片复用了 {p.preview.stats.hits} / {p.preview.stats.segments} 段画面</p>}
        </div>
        {review&&<label className="tick row pd-note" title="首次导出可能更慢。只复用已核验的成片画面，每次重做混音和来源检查。">
          <input type="checkbox" aria-label="复用成片画面" checked={reuse} disabled={busy||stale||previous}
            onChange={e=>setReuse(e.target.checked)}/>复用成片画面 · 试用
        </label>}
        {p.output?.stats?.reuse&&<p className="pd-note">成片复用了 {p.output.stats.hits} / {p.output.stats.segments} 段画面，混音已更新</p>}
        {p.output?.stats?.reuseFallback&&<p className="pd-note">复用不可用，已完整导出</p>}
        <SourceStatus p={p}/>
        {p.output&&<div className="pd-proof selectable">
          <CheckCircle2/> 已核验尺寸、音视频流与解码
          <p>{p.output.relative}</p><code>SHA-256　{p.output.hash}</code>
        </div>}
      </div>
    </div>
    <footer className="bar">
      <div className="row pd-state"><i className={'pd-dot '+p.state}/>{states[p.state]}</div>
      <div className="row wrap">
        {!['done','cancelled'].includes(p.state)&&<button className="btn flat" disabled={busy||p.state==='pausing'} onClick={()=>control('cancel')}><Square/>取消制作</button>}
        {runningNow&&<button className="btn" disabled={busy||p.state==='pausing'} onClick={()=>control('pause')}><Pause/>暂停</button>}
        {(review||!p.film&&['failed','paused','interrupted'].includes(p.state))&&p.spec.ids.length<150&&<button className="btn" disabled={busy||stale} onClick={()=>add(true)}><Plus/>{review?'添加备选':'补充素材'}</button>}
        {!p.film&&!p.spec.allowShort&&p.state==='failed'&&(!!p.shortfallMs||!!p.gaps.length)&&<button className="btn" disabled={busy} onClick={()=>control('accept_short')}>接受短版</button>}
        {p.film&&!runningNow&&!['done','cancelled'].includes(p.state)&&<button className="btn" disabled={busy} onClick={()=>control('refresh')}><RefreshCw/>刷新审片</button>}
        {['paused','interrupted','failed'].includes(p.state)&&!stale&&<button className="btn primary" disabled={busy} onClick={()=>control(p.state==='failed'?'retry':'resume')}>
          <RotateCcw/>{p.state==='failed'?'重试未完成步骤':'继续制作'}</button>}
        {review&&<button className="btn primary" disabled={busy||stale||previous||!!rejected||!!failed&&failed===artifact?.id||artifact?.visibility?.issues.some(v=>v.level==='error')} onClick={()=>control('approve')}>确认并导出<ArrowRight/></button>}
        {p.output&&<><button className="btn" onClick={()=>reveal('manifest')}><FileJson2/>来源表</button>
          <button className="btn primary" onClick={()=>reveal('export')}><FolderOpen/>查看成片</button></>}
      </div>
    </footer>
    {supplement&&<div className="shade"><div className="modal pd-supplement col" role="dialog" aria-label="补充素材">
      {review&&<p>仅分析选中的本地素材，保留当前审片与锁定镜头。选中备选并确认替换后才会生成新版。</p>}
      <MaterialPicker selected={ids} set={pick} forProject={p.spec.project??''} limit={Math.min(100,150-p.spec.ids.length)} exclude={p.sources.flatMap(s=>s.asset?[s.asset]:[])}/>
      <footer className="row end"><button className="btn" onClick={()=>add(false)}>返回</button>
        <button className="btn primary" disabled={busy||!ids.length} onClick={()=>control('supplement')}>{review?'确认添加备选':'添加并继续'}</button></footer>
    </div></div>}
  </div>
}
