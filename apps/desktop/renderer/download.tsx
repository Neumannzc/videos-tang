import {isPicture} from '../../../packages/studio/model'
import {useEffect,useState} from 'react'
import {AlertCircle,ArrowDownToLine,CheckCircle2,ChevronRight,CircleDashed,CopyCheck,Download as DownloadIcon,
  Folder,FolderOpen,Inbox,Link2,ListChecks,PauseCircle,RotateCw,Scissors,Search,Trash2,X} from 'lucide-react'
import {Choice,date,desk,Empty,IconButton,Notice,ProjectPicker,Select,running,Spinner,
  type Job,type JobKind} from './common'
const kinds:Record<JobKind,string>={render:'成片',analysis:'智能分析',batch:'批处理',pack:'工程打包',unpack:'导入工程',record:'录音',download:'下载',compare:'对比',proxy:'兼容预览',export:'导出',scan:'扫描',backup:'备份',migration:'迁移',import:'导入'}
export function JobRow({job:j,compact=false}:{job:Job;compact?:boolean}){
  const {act,lib,edit,view,ask,film,analyze,produce}=desk()
  const asset=lib.assets.find(a=>a.id===j.asset&&!a.trashed)
  const source=j.ready&&j.resume&&lib.assets.find(a=>a.id===j.resume!.source&&!a.trashed)
  const canRetry=!j.workflow&&['cancelled','error','interrupted'].includes(j.state)
  const batch=lib.jobs.filter(v=>v.batch===j.batch&&running(v))
  const cancelBatch=async()=>{
    if(await ask({title:'取消这一批任务',description:'将停止 '+batch.length+' 个未完成的任务，已完成的结果会保留。',accept:'取消这批任务',danger:true}))await act('jobs.cancel',{id:j.batch,batch:true})
  }
  return <div className={'job row '+j.state+(compact?' compact':'')} data-job={j.id}>
    <div className="job-icon">{j.state==='running'?<Spinner/>:j.state==='queued'?<CircleDashed/>:j.state==='existing'?<CopyCheck/>:j.state==='done'?<CheckCircle2/>:j.state==='error'?<AlertCircle/>:<PauseCircle/>}</div>
    <div className="grow">
      <div className="job-title row small-gap"><span className="ellipsis" title={j.name}>{j.name}</span>{j.session&&<small>Agent</small>}</div>
      <div className="job-meta row small-gap"><span>{kinds[j.kind]}</span><i/> <strong>{j.stage}</strong>{j.state==='running'&&<span>{j.progress}%</span>}{!compact&&<><i/><span>{date(j.created,true)}</span></>}</div>
      {j.state==='running'&&<progress max="100" value={j.progress}/>}
      {j.message&&<div className="job-msg selectable">{j.message}</div>}
      {!compact&&j.path&&!asset&&<small className="job-path selectable">{j.path}</small>}
    </div>
    <div className="job-actions row small-gap">
      {j.workflow&&<button className="btn small" onClick={()=>produce(j.workflow)}>查看制作</button>}
      {!j.workflow&&running(j)&&batch.length>1&&<button className="btn small flat" onClick={cancelBatch}>取消整批</button>}
      {!j.workflow&&running(j)&&<IconButton title="取消任务" onClick={()=>act('jobs.cancel',{id:j.id})}><X/></IconButton>}
      {canRetry&&<button className="btn small" onClick={()=>act('jobs.retry',{id:j.id})}><RotateCw/>重试</button>}
      {asset&&<button className="btn small" onClick={()=>view(asset)}>查看</button>}
      {j.film&&<button className="btn small tinted" onClick={()=>film(j.film)}>打开工程</button>}
      {asset&&j.kind==='analysis'&&<button className="btn small tinted" onClick={()=>analyze(asset.id)}>查看镜头</button>}
      {asset&&!asset.missing&&!isPicture(asset.file)&&asset.width>0&&(asset.kind==='raw'||asset.clip)&&<button className="btn small tinted" onClick={()=>edit(asset)}><Scissors/>{asset.kind==='clip'?'重剪':'去剪辑'}</button>}
      {j.path&&!asset&&<button className="btn small" onClick={()=>act('reveal',{job:j.id})}><FolderOpen/>定位</button>}
      {source&&<button className="btn small tinted" onClick={()=>edit(source,j)}>查看对比</button>}
      {!compact&&j.kind==='compare'&&j.ready&&<button className="btn small" onClick={()=>act('discard',{id:j.id})}>清除预览</button>}
    </div>
  </div>
}
export function Tasks({target}:{target?:string}){
  const {lib,act,ask}=desk()
  const [group,setGroup]=useState('all')
  const count=lib.jobs.filter(running).length
  const failed=lib.jobs.filter(j=>['error','interrupted'].includes(j.state))
  const finished=lib.jobs.filter(j=>['done','existing'].includes(j.state))
  const subset=group==='active'?lib.jobs.filter(running):group==='error'?failed:group==='done'?finished:lib.jobs
  useEffect(()=>{
    setGroup('all')
    if(target)requestAnimationFrame(()=>document.querySelector('[data-job="'+target+'"]')?.scrollIntoView({block:'center'}))
  },[target])
  const clear=async()=>{
    if(await ask({title:'清理任务记录',description:'清除已结束的任务记录。素材文件、进行中的任务和待选对比结果均会保留。',accept:'清理记录'}))await act('jobs.clear')
  }
  return <div className="tasks-panel col">
    <div className="tasks-top bar wrap">
      <Choice value={group} change={setGroup} label="任务状态" items={[['all','全部 '+lib.jobs.length],['active','进行中 '+count],['done','已完成 '+finished.length],['error','异常 '+failed.length]]}/>
      <button className="btn flat small" onClick={clear} disabled={lib.jobs.length===count}><Trash2/>清理记录</button>
    </div>
    {lib.jobsTruncated&&<small className="task-cap">任务记录较大，下面仅展示部分近期记录。清理记录会处理所有已结束的任务。</small>}
    <div className="scroll grow tasks-list">
      {subset.length?subset.map(j=><JobRow key={j.id} job={j}/>):<Empty icon={<ListChecks/>} title="没有对应的任务" info="下载、导入、导出和备份任务会出现在这里。"/>}
    </div>
  </div>
}
export function Download(){
  const {data,lib,act,open,project,toast,settings}=desk()
  const [text,setText]=useState('')
  const [category,setCategory]=useState('链接下载')
  const [quality,setQuality]=useState('0')
  const [target,setTarget]=useState('')
  const [fold,setFold]=useState(false)
  const [busy,setBusy]=useState(false)
  const [preview,setPreview]=useState<any[]>([])
  const [batch,setBatch]=useState('')
  const links=Array.from(new Set(text.split(/[\n\r]+/).map(t=>t.trim()).filter(Boolean)))
  const entries=lib.jobs.filter(j=>j.kind==='download')
  const recent=entries.filter(j=>!batch||j.batch===batch)
  const disabled=busy||!links.length||links.length>50
  const damaged=data.env.health.some(h=>['media','python','base'].includes(h.part)&&h.state==='error')
  const inspect=async()=>{
    setBusy(true)
    const info=await act('inspect',{links})
    if(info)setPreview(info)
    setBusy(false)
  }
  const submit=async()=>{
    if(disabled||damaged)return
    setBusy(true)
    const jobs=await act<Job[]>('download',{links,height:Number(quality),category:target?'另存文件':category,folder:target||undefined,project:target?undefined:project})
    if(jobs?.length){
      setText('');setPreview([]);setBatch(jobs[0].batch)
      toast('已提交 '+jobs.length+' 个下载任务')
    }
    setBusy(false)
  }
  return <div className="download-panel scroll">
    <div className="download-inner">
      <header className="bar"><div className="row"><div className="dl-art"><ArrowDownToLine/></div><div>
        <h1>链接下载</h1><small>公开作品链接、分享文本或 BV 号，每行一条</small>
      </div></div><ProjectPicker/></header>
      {damaged&&<Notice>下载组件需要修复。<button className="link" onClick={()=>settings('runtime')}>检查运行环境</button></Notice>}
      <div className="download-entry">
        <textarea aria-label="作品链接" disabled={busy} value={text} onChange={e=>{setText(e.target.value);setPreview([])}} placeholder={'粘贴作品链接，例如 https://www.bilibili.com/video/BV…\n指定分 P 可使用 BV号:2'} onKeyDown={e=>{if((e.ctrlKey||e.metaKey)&&e.key==='Enter')void submit()}}/>
        <div className="bar"><button className="link" onClick={()=>setFold(!fold)}><Link2/>{fold?'收起说明':'支持哪些链接'}</button>
          <div className="row"><small className={links.length>50?'negative':''}>{links.length} / 50</small><button className="btn small" disabled={disabled} onClick={inspect}><Search/>检查链接</button></div>
        </div>
      </div>
      {fold&&<p className="dl-help">可识别 B 站、抖音、小红书、快手、微博、西瓜视频、YouTube、TikTok 等站点的单条作品。链接可识别时仍可能受登录、画质权限和站点限制影响。仅下载有权使用的内容。</p>}
      {preview.length>0&&<div className="parsed">
        {preview.map((p,i)=><div className="row" key={i}>{p.error?<AlertCircle className="negative"/>:<CheckCircle2 className="positive"/>}
          <span className="ellipsis grow">{i+1}. {p.error||[p.site,p.key||'短链接',p.site==='B站'&&'P'+p.page].filter(Boolean).join(' · ')}</span>
          <small className="ellipsis">{links[i]?.slice(0,50)}</small></div>)}
      </div>}
      <div className="dl-options row wrap">
        <label className="field grow">归档分类<input aria-label="下载分类" list="dl-cats" disabled={!!target} placeholder="链接下载" value={category} onChange={e=>setCategory(e.target.value)}/></label>
        <datalist id="dl-cats">{[...new Set(lib.assets.filter(a=>a.kind==='raw').map(a=>a.topic))].map(k=><option key={k} value={k}/>)}</datalist>
        <div className="field">清晰度上限<Select label="清晰度上限" value={quality} change={setQuality}>{[0,360,480,720,1080,1440,2160].map(n=><option key={n} value={n}>{n?n+'p':'自动 · B 站 1080p'}</option>)}</Select></div>
        <button className="btn primary" disabled={disabled||damaged} onClick={submit}>{busy?<Spinner/>:<DownloadIcon/>}开始下载{links.length>1?' '+links.length+' 条':''}</button>
      </div>
      <div className="dl-location row">
        <Folder/><span className="ellipsis" title={target||lib.workspace+'/videos-materials'}>{target?'仅另存到 '+target:'原始素材库 · videos-materials'}</span>
        <button className="link" onClick={async()=>{if(target)setTarget('');else{const dir=await act('folder');if(dir)setTarget(dir)}}}>{target?'改为入库':'仅另存到文件夹'}</button>
        <small className="spacer">Ctrl + Enter</small>
      </div>
      <div className="recent">
        <div className="bar"><h3>{batch?'本批任务':'最近下载'} <small>{recent.length}</small></h3><div className="row">
          {batch&&<button className="link" onClick={()=>setBatch('')}>全部下载</button>}
          <button className="link" onClick={()=>open('tasks')}>任务中心<ChevronRight/></button></div>
        </div>
        {recent.length?<>{recent.slice(0,batch?50:8).map(j=><JobRow key={j.id} job={j} compact/>)}</>:<div className="recent-empty"><Inbox/>粘贴链接后即可开始，下载进度会显示在这里</div>}
      </div>
    </div>
  </div>
}
