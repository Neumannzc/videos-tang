import {useEffect,useMemo,useState} from 'react'
import {Check,ChevronLeft,ChevronRight,Clapperboard,FolderOpen,Link2,Search,Settings2,Upload} from 'lucide-react'
import {clock,desk,Empty,IconButton,Notice,pic,Select,Spinner,type Asset,type Job} from './common'
import type {CreateVideo,ProductionSpec,Summary} from '../../../packages/workflow/model'
import type {Launch} from './production'

const ratios:ProductionSpec['ratio'][]=['9:16','16:9','1:1','3:4','4:3']
const wide=(v:string)=>{const [w,h]=v.split(':').map(Number);return w>h}
const parseLinks=(text:string)=>text.split(/[\s，,、]+/).map(s=>s.trim()).filter(Boolean)
const segments=(s:string)=>s.split(/[\n，、,→]+/).map(s=>s.trim()).filter(Boolean)
const usable=(a:Asset)=>!a.trashed&&!a.missing&&!a.hashMismatch&&a.width>0
function hints(raw=''){
  // Offline entry only pre-fills explicit parameters. Free text is displayed
  // for review, and no network or download permission is inferred from it.
  const s=raw.normalize('NFKC')
  const seconds=s.match(/(\d+(?:\.\d+)?)\s*(秒|分钟|分|s\b)/i)
  const n=s.match(/(\d+)\s*(?:条|份|个)\s*(?:本地)?(?:原片|视频|素材)/)
  const ratio=ratios.find(v=>s.includes(v))??(/横屏/.test(s)?'16:9':/方形/.test(s)?'1:1':'9:16')
  const terms=s.match(/(?:分镜|画面顺序)\s*[:为]\s*([^。；;\n]+)/)?.[1]??''
  return {ratio,terms,local:Number(n?.[1]||10),seconds:seconds?+seconds[1]*(seconds[2].startsWith('分')?60:1):30,
    count:Number(s.match(/(\d+)\s*(?:个|段)?镜头/)?.[1]||0),silent:/静音|去掉?原声/.test(s)&&!/不静音/.test(s)}
}

export function MaterialPicker({selected,set,exclude=[],limit=150,forProject}:{selected:string[];set:(v:string[])=>void;exclude?:string[];limit?:number;forProject?:string}){
  const {lib,act,project:active,toast}=desk()
  const project=forProject??active
  const [query,search]=useState(''),[page,turn]=useState(0),[jobs,wait]=useState<string[]>([])
  const [scope,filter]=useState(!!project)
  const group=lib.projects.find(p=>p.id===project)
  const items=useMemo(()=>{
    const avoid=new Set(exclude)
    const inProject=scope&&group?new Set(group.assets):undefined
    return lib.assets.filter(a=>usable(a)&&!avoid.has(a.id)&&(!inProject||inProject.has(a.id))&&
      (!query||[a.title,a.topic,a.author,a.sub].join(' ').toLowerCase().includes(query.toLowerCase())))
  },[lib.assets,query,exclude,group,scope])
  const pages=Math.max(1,Math.ceil(items.length/32)),offset=Math.min(page,pages-1)*32
  const visible=items.slice(offset,offset+32)
  useEffect(()=>{
    if(!jobs.length)return
    const rows=jobs.map(id=>lib.jobs.find(j=>j.id===id))
    if(rows.some(j=>!j||j.state==='queued'||j.state==='running'))return
    const added=rows.flatMap(j=>j?.asset?[j.asset]:[])
    if(!added.every(id=>lib.assets.some(a=>a.id===id)))return
    const ids=added.filter(id=>!exclude.includes(id)&&usable(lib.assets.find(a=>a.id===id)!))
    if(ids.length)set([...new Set([...selected,...ids])].slice(0,limit))
    if(ids.length<jobs.length)toast('部分文件未入选，请检查画面或任务状态。')
    wait([])
  },[lib.assets,lib.jobs,jobs])
  const upload=async()=>{
    const list=await act<Job[]>('import',{project})
    if(list?.length){wait(list.map(j=>j.id));search('');turn(0)}
  }
  const toggle=(id:string)=>{
    if(selected.includes(id))set(selected.filter(x=>x!==id))
    else if(selected.length<limit)set([...selected,id])
    else toast('本次最多选择 '+limit+' 条本地素材。')
  }
  return <div className="pd-picker col">
    <div className="bar"><h3>本地素材 <small>{selected.length} 条已选</small></h3>
      <button className="btn small" onClick={upload} disabled={!!jobs.length}>{jobs.length?<Spinner/>:<Upload/>}导入并选中</button>
    </div>
    <div className="pd-search row"><Search/><input aria-label="筛选制作素材" placeholder="搜索名称、分类或作者" value={query} onChange={e=>{search(e.target.value);turn(0)}}/></div>
    <div className="bar pd-filter">
      <div className="row small-gap">
        <button className="link" onClick={()=>set(items.slice(0,Math.min(10,limit)).map(a=>a.id))}>最近 {Math.min(10,limit)} 条</button>
        <button className="link" onClick={()=>set(items.slice(0,limit).map(a=>a.id))}>全选{items.length>limit?'前 '+limit+' 条':''}</button>
        <button className="link" disabled={!selected.length} onClick={()=>set([])}>清空</button>
      </div>
      {group&&<label title={group.name}><input type="checkbox" checked={scope} disabled={!!forProject} onChange={e=>{filter(e.target.checked);turn(0)}}/>当前项目</label>}
    </div>
    <div className="pd-materials scroll grow">
      {visible.map(a=><button className={selected.includes(a.id)?'chosen':''} key={a.id} aria-pressed={selected.includes(a.id)} onClick={()=>toggle(a.id)}>
        <span className="pd-check">{selected.includes(a.id)&&<Check/>}</span><img loading="lazy" src={pic(a.id)} alt=""/>
        <div className="grow"><strong className="ellipsis" title={a.title}>{a.title}</strong><small>{clock(a.duration)}　{a.width} × {a.height}</small></div>
      </button>)}
      {!visible.length&&<Empty title={query?'找不到匹配素材':'暂无可选画面'} icon={<FolderOpen/>} info="可导入本地视频和图片，或粘贴作品链接。"/>}
    </div>
    {pages>1&&<div className="row pd-pages"><IconButton title="上一页素材" onClick={()=>turn(page-1)} disabled={page<=0}><ChevronLeft/></IconButton>
      {offset/32+1} / {pages}<IconButton title="下一页素材" disabled={page>=pages-1} onClick={()=>turn(page+1)}><ChevronRight/></IconButton></div>}
  </div>
}
export function CreateProduction({start,started}:{start:Launch;started:(id:string)=>void}){
  const {act,data,lib,settings,project,ask,toast}=desk()
  const initial=hints(start.brief)
  const [picked,choose]=useState<string[]>(()=>{
    const group=lib.projects.find(p=>p.id===project)
    return start.ids??lib.assets.filter(a=>usable(a)&&(!group||group.assets.includes(a.id))).slice(0,Math.min(initial.local,100)).map(a=>a.id)
  })
  const [name,rename]=useState('新视频'),[title,caption]=useState(''),[query,type]=useState(initial.terms)
  const [seconds,length]=useState(String(initial.seconds)),[count,number]=useState(String(initial.count||Math.min(8,picked.length||8)))
  const [ratio,shape]=useState(initial.ratio),[silent,mute]=useState(initial.silent),[fade,dissolve]=useState(false)
  const [captions,subs]=useState(false),[avoidUsed,avoid]=useState(false),[allowShort,short]=useState(false)
  const [first,chooseFirst]=useState(''),[mustUseAll,requireAll]=useState(false)
  const [required,requireOne]=useState<string[]>([])
  const [vision,understand]=useState(!!data.env.local?.vision)
  const [preference,prefer]=useState<ProductionSpec['preference']>('balanced')
  const firstAsset=picked.includes(first)?first:undefined
  const requiredIds=picked.filter(k=>required.includes(k)||k===firstAsset)
  const byId=useMemo(()=>new Map(lib.assets.map(a=>[a.id,a])),[lib.assets])
  const [text,links]=useState(''),[max,download]=useState(0),[resolution,size]=useState<ProductionSpec['resolution']>(1080)
  const [delivery,mode]=useState<ProductionSpec['delivery']>('review'),[busy,loading]=useState(false),[advanced,expand]=useState(false)
  const remote=parseLinks(text)
  const terms=segments(query)
  const submit=async()=>{
    if(busy)return
    if(terms.length>+count)return toast('每个分镜至少需要一个镜头，请增加镜头数。',true)
    if(!picked.length&&!remote.length&&!max)return toast('请选择素材或添加作品链接。',true)
    if(max&&!terms.length)return toast('按缺口补充需要填写分镜关键词。',true)
    if((mustUseAll?picked.length+remote.length:requiredIds.length)>+count)return toast('必用素材多于镜头数量，请增加镜头数或减少必用素材。',true)
    if(remote.length||max||delivery==='export'){
      const summary=[picked.length+' 条本地素材',remote.length?'下载指定作品 '+remote.length+' 条':'',
        max?'缺镜头时从 B 站额外下载最多 '+max+' 条':'',delivery==='export'?'完成后直接导出':'生成审片'].filter(Boolean)
      const ok=await ask({title:'确认制作范围',description:summary.join(' · '),accept:'确认开始'})
      if(!ok)return
    }
    loading(true)
    const spec:CreateVideo={project:project||undefined,ids:picked,links:remote,queries:terms,count:+count,seconds:+seconds,ratio,name,silent,fade,captions,title,
      delivery,maxDownloads:max,resolution,allowShort,avoidUsed,firstAsset,requiredIds,mustUseAll,preference,vision:vision&&!!terms.length}
    const summary=await act<Summary>('video.create_video',spec)
    loading(false)
    if(summary)started(summary.id)
  }
  return <div className="pd-new col">
    <header className="bar"><h2><Clapperboard/>新建制作</h2><small>工程和成片保存在当前工作区</small></header>
    <div className="pd-form grow">
      <div className="pd-inputs col">
        <MaterialPicker selected={picked} set={choose}/>
        <div className="pd-links">
          <label htmlFor="pd-links"><Link2/>指定作品 <small>可选</small></label>
          <textarea id="pd-links" value={text} onChange={e=>links(e.target.value)} placeholder="每行一个作品链接或 BV 编号，支持分 P"/>
        </div>
      </div>
      <div className="pd-settings scroll">
        {start.brief&&<Notice>已尝试从文字中提取时长、比例和数量，请核对其余要求。<div className="pd-original selectable">{start.brief}</div></Notice>}
        <label>视频名称<input maxLength={70} value={name} onChange={e=>rename(e.target.value)}/></label>
        <div className="pd-duo">
          <label>目标时长（秒）<input type="number" min=".5" max="3600" step=".5" value={seconds} onChange={e=>length(e.target.value)}/></label>
          <label>镜头数量<input type="number" min="1" max="100" value={count} onChange={e=>number(e.target.value)}/></label>
        </div>
        <div className="pd-group">画幅
          <div className="pd-ratios">{ratios.map(v=><button key={v} aria-pressed={v===ratio} onClick={()=>shape(v)}>
            <i style={{aspectRatio:v.replace(':','/'),height:wide(v)?'auto':17,width:wide(v)?20:'auto'}}/>{v}
          </button>)}</div>
        </div>
        <label>分镜顺序 <small>按行或顿号分隔，留空自动选片</small>
          <textarea value={query} onChange={e=>type(e.target.value)} placeholder="清晨、街头、夜景"/>
        </label>
        <label>片头文字 <small>可选</small><input maxLength={240} value={title} onChange={e=>caption(e.target.value)} placeholder="叠加在前 3 秒"/></label>
        <div className="pd-toggles">
          <label><input type="checkbox" checked={silent} onChange={e=>mute(e.target.checked)}/>去原声</label>
          <label><input type="checkbox" checked={captions} onChange={e=>subs(e.target.checked)}/>识别字幕</label>
          <label><input type="checkbox" checked={fade} onChange={e=>dissolve(e.target.checked)}/>淡入淡出</label>
        </div>
        {!!picked.length&&<div className="pd-group">指定开头
          <Select label="开头原片" value={firstAsset||''} change={chooseFirst}>
            <option value="">自动选择</option>
            {picked.map((k,n)=><option value={k} key={k}>{n+1} · {byId.get(k)?.title||'原片已移走'}</option>)}
          </Select>
        </div>}
        <button className="link" onClick={()=>expand(!advanced)} aria-expanded={advanced}><Settings2/>{advanced?'收起选片设置':'选片与补素材设置'}</button>
        {advanced&&<div className="pd-advanced">
          <div className="bar">本次选片偏好<Select label="本次选片偏好" value={preference||'balanced'} change={v=>prefer(v as ProductionSpec['preference'])}>
            <option value="balanced">综合匹配</option><option value="quality">画质优先</option><option value="long">长镜头优先</option>
          </Select></div>
          <label><input type="checkbox" checked={mustUseAll} onChange={e=>requireAll(e.target.checked)}/>每条已选原片和指定作品都要入片</label>
          {!mustUseAll&&!!picked.length&&<details className="pd-required">
            <summary>指定必用原片 · {requiredIds.length} 条</summary>
            <div className="scroll">{picked.map((k,n)=><label key={k}>
              <input type="checkbox" disabled={k===firstAsset} checked={requiredIds.includes(k)}
                onChange={e=>requireOne(e.target.checked?[...required,k]:required.filter(id=>id!==k))}/>
              <span className="ellipsis">{n+1} · {byId.get(k)?.title||'原片已移走'}</span>
            </label>)}</div>
          </details>}
          {!!terms.length&&!data.env.local?.vision&&<button className="link" onClick={()=>settings('local')}>启用本地图文模型</button>}
          {!!terms.length&&data.env.local?.vision&&<label><input type="checkbox" checked={vision} onChange={e=>understand(e.target.checked)}/>用本机图文模型匹配分镜</label>}
          <label><input type="checkbox" checked={avoidUsed} onChange={e=>avoid(e.target.checked)}/>跳过工程已使用的素材</label>
          <label><input type="checkbox" checked={allowShort} onChange={e=>short(e.target.checked)}/>允许镜头或时长不足时先生成短版</label>
          {data.env.bili?<div className="row"><label><input type="checkbox" checked={!!max} onChange={e=>download(e.target.checked?2:0)}/>缺镜头时从 B 站补充</label>
            {!!max&&<label>最多<input type="number" aria-label="最多补充数量" min={1} max={12} value={max} onChange={e=>download(+e.target.value)}/>条</label>}</div>:
            <button className="link" onClick={()=>settings('platform')}>启用 B 站后可按分镜补素材</button>}
        </div>}
        <div className="pd-duo">
          <div className="pd-group">交付方式<Select label="交付方式" value={delivery} change={v=>mode(v as ProductionSpec['delivery'])}>
            <option value="review">先审片</option><option value="export">直接导出</option>
          </Select></div>
          <div className="pd-group">成片分辨率<Select label="成片分辨率" value={String(resolution)} change={v=>size(Number(v) as ProductionSpec['resolution'])}>
            {[540,720,1080,2160].map(n=><option value={n} key={n}>{n}p</option>)}</Select></div>
        </div>
      </div>
    </div>
    <footer className="bar">
      <span>已选 {picked.length} 条本地素材{remote.length?' · '+remote.length+' 条作品':''}{max?' · 最多补充 '+max+' 条':''}</span>
      <button className="btn primary" onClick={submit} disabled={busy}>{busy?<Spinner/>:<Clapperboard/>}{delivery==='review'?'开始制作审片':'开始制作并导出'}</button>
    </footer>
  </div>
}
