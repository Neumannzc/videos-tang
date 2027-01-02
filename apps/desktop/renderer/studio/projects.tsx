import {useCallback,useEffect,useState} from 'react'
import {Archive,ArchiveRestore,ArrowRight,Box as Bundle,Check,Clapperboard,Copy,FilePlus2,FolderOpen,History,PackageOpen,Pencil,Search,Video} from 'lucide-react'
import {api,clock,date,desk,Empty,IconButton,Notice,pic,Spinner,type Job} from '../common'
import {formatTime,project,type Film,type FilmCard} from '../../../../packages/studio/model'
import {Layer,Sizes} from './fields'
import {flushStudio} from './saving'
import {Output} from './output'
import {lastPosition} from './position'
import {itemActions} from '../item-actions'
import {MiniTimeline,useReview,editPoint} from './overview'
import {overviewPins,pinLabels} from '../../../../packages/studio/overview'

export function CreateFilm({close,after}:{close:()=>void;after?:(f:Film)=>void}){
  const {act,film,toast}=desk()
  const [name,set]=useState('新工程 '+date(Date.now(),true).slice(5).replaceAll(':','-'))
  const [cfg,change]=useState({width:1920,height:1080,fps:30})
  const create=async()=>{
    if(!await flushStudio())return toast('请先结束录音或保存当前工程。',true)
    const f=await act<Film>('studio.create',{film:project(name.trim(),cfg.width,cfg.height,cfg.fps)})
    if(f){close();if(after)after(f);else film(f.id)}
  }
  return <Layer title="新建剪辑工程" close={close}>
    <label className="m-field"><span>工程名称</span><input autoFocus aria-label="工程名称" onFocus={e=>e.target.select()} value={name} onChange={e=>set(e.target.value)}
      onKeyDown={e=>{if(e.key==='Enter'&&!e.nativeEvent.isComposing)void create()}}/></label>
    <Sizes {...cfg} set={v=>change({...cfg,...v})}/>
    <footer className="row end"><button className="btn" onClick={close}>取消</button><button className="btn primary" disabled={!name.trim()} onClick={create}>创建工程</button></footer>
  </Layer>
}

export function Versions({id,name,close}:{id:string;name:string;close:()=>void}){
  const {act,ask,film}=desk()
  const [rows,show]=useState<{revision:number;at:number;file:string}[]>([])
  useEffect(()=>{void act('studio.history',{id}).then(list=>show(list||[]))},[id])
  const load=async(version:string)=>{
    const title=await ask({title:'恢复为新工程',value:name.slice(0,50)+' · 恢复',accept:'恢复'})
    if(!title)return
    const result=await act<Film>('studio.copy',{id,version,name:title})
    if(result){close();film(result.id)}
  }
  return <Layer title="历史版本" close={close}>
    <small>保存的版本最多保留 40 份。恢复时会新建副本。</small>
    <div className="scroll">{!rows.length&&<Notice>暂无历史版本</Notice>}
      {rows.map(r=><div className="bar version-row" key={r.file}>
        <b>版本 {r.revision}</b><small>{date(r.at,true)}</small><button className="link" onClick={()=>load(r.file)}>恢复副本<ArrowRight/></button>
      </div>)}</div>
  </Layer>
}
function ProjectSummary({card}:{card:FilmCard}){
  const {act,film:open,lib,toast,app}=desk()
  const [f,show]=useState<Film>()
  const [failed,error]=useState(false)
  const {detail,label}=useReview(card.id,card.revision)
  useEffect(()=>{
    if(app!=='projects')return
    let gone=false
    void act<Film>('studio.open',{id:card.id}).then(v=>{
      if(!gone){show(v);error(!v||v.revision!==card.revision)}
    })
    return ()=>{gone=true}
  },[act,card.id,card.revision,app])
  if(failed)return <small>工程已变化，请重新展开。</small>
  if(!f)return <Spinner/>
  const resume=lastPosition(lib.id,f)
  const pins=overviewPins(f,f.revision,detail)
  const pending=detail?.state==='review'?detail.decisions.filter(d=>d.feedback!=='keep'||d.captionReview?.length):[]
  const jump=async(at:number,pin?:typeof pins[number])=>{
    if(!await flushStudio())return toast('请先保存正在编辑的工程。',true)
    open(f.id,undefined,editPoint(f.id,f.revision,at,pin,detail))
  }
  return <section className="project-summary col">
    <MiniTimeline film={f} pins={pins} head={resume&&resume!=='stale'?resume.at:undefined} jump={jump}/>
    {resume==='stale'?<small>上次位置属于旧版，请在总览重新定位。</small>:resume&&
      <button className="link" onClick={async()=>{if(await flushStudio())open(f.id,undefined,resume)
        else toast('请先保存正在编辑的工程。',true)}}>从 {formatTime(resume.at)} 继续</button>}
    {label&&<small>{label}</small>}
    {detail?.state==='review'&&<small>待复核 {pending.length} 个镜头 · {pins.filter(p=>p.kind==='caption').length} 句字幕</small>}
    {!!pending.length&&<select value="" aria-label="待复核镜头" onChange={e=>{
      const d=pending[+e.target.value]
      if(d)void jump(d.start,{kind:'replace',at:d.start,end:d.start+d.length,item:d.clip,clip:d.clip,asset:d.chosen.asset,label:d.chosen.title})
    }}>
      <option value="" disabled>定位待复核镜头</option>
      {pending.map((d,n)=><option key={d.clip} value={n}>{formatTime(d.start)} · {d.chosen.title}</option>)}
    </select>}
    {!!pins.length&&<select value="" aria-label="工程标记" onChange={e=>{
      const pin=pins[+e.target.value]
      if(pin)void jump(pin.at,pin)
    }}>
      <option disabled value="">全部标记 · {pins.length}</option>
      {pins.map((p,n)=><option key={n} value={n}>{pinLabels[p.kind]} · {p.label}</option>)}
    </select>}
  </section>
}
export function Projects(){
  const {act,ask,film,lib,app,task,open}=desk()
  const [list,show]=useState<FilmCard[]>()
  const [dialog,setDialog]=useState<'new'|FilmCard[]|FilmCard>()
  const [archived,hide]=useState(false),[query,set]=useState(''),[selected,choose]=useState<string[]>([])
  const [focus,focusOn]=useState<string>()
  const [expanded,toggle]=useState<string>()
  const load=useCallback(async()=>{const data=await act<FilmCard[]>('studio.list',{grid:true});if(data)show(data)},[act])
  useEffect(()=>{
    if(app!=='projects')return
    void load()
    return api.listen(({event})=>{if(event==='films'||event==='refresh')void load()})
  },[app,load])
  const cards=(list||[]).filter(f=>!!f.archived===archived&&(f.name+' '+f.note).toLowerCase().includes(query.trim().toLowerCase()))
  const current=cards.find(v=>v.id===focus)||cards[0]
  const exportable=cards.filter(f=>selected.includes(f.id)&&!f.damaged&&f.items>0)
  const assets=new Map(lib.assets.filter(a=>!a.trashed&&!a.missing).map(a=>[a.id,a]))
  const preview=(f:FilmCard)=>f.sources.map(id=>assets.get(id)).find(a=>a?.width)
  const lost=(f:FilmCard)=>f.sources.filter(id=>!assets.has(id))
  const packageFilm=async(id?:string)=>{
    const job=await act<Job>(id?'studio.pack':'studio.unpack',{id})
    if(job)task(job)
  }
  const duplicate=async(f:FilmCard,rename=false)=>{
    const name=await ask({title:rename?'修改工程名称':'复制工程',value:rename?f.name:f.name.slice(0,50)+' · 副本',accept:'保存'})
    if(!name)return
    if(rename){
      const copy=await act<Film>('studio.open',{id:f.id})
      if(copy&&await act('studio.save',{film:{...copy,name},checkpoint:true},'已修改名称'))void load()
    }else{
      const copy=await act<Film>('studio.copy',{id:f.id,name},'已创建副本')
      if(copy)focusOn(copy.id)
    }
  }
  const archive=async(f:FilmCard)=>{
    if(!archived&&!await ask({title:'归档工程',description:'工程和素材将保留，归档后可在这里恢复。',accept:'归档'}))return
    if(await act('studio.archive',{id:f.id,hide:!archived}))void load()
  }
  return <div className="film-manager col">
    <header className="bar fm-header">
      <div><h2>剪辑工程</h2><small>{list?.length||0} 个工程 · 本地自动保存</small></div>
      <div className="row small-gap"><button className="btn" onClick={()=>packageFilm()}><PackageOpen/>导入工程包</button>
        <button className="btn primary" onClick={()=>setDialog('new')}><FilePlus2/>新建工程</button></div>
    </header>
    <div className="bar fm-filters">
      <div className="row small-gap"><button className={'btn small '+(!archived?'tinted':'flat')} onClick={()=>{hide(false);choose([])}}>最近编辑</button>
        <button className={'btn small '+(archived?'tinted':'flat')} onClick={()=>{hide(true);choose([])}}><Archive/>归档</button></div>
      <div className="row"><label className="m-search"><Search/><input placeholder="搜索工程" aria-label="搜索工程" value={query} onChange={e=>set(e.target.value)}/></label>
        {!archived&&<button className="btn small" onClick={()=>setDialog(exportable)} disabled={!exportable.length}>批量导出{exportable.length?' · '+exportable.length:''}</button>}</div>
    </div>
    {!list?<Empty icon={<Spinner/>} title="加载工程"/>:!cards.length?<Empty icon={<Clapperboard/>} title={query?'没有匹配工程':archived?'还没有归档工程':'从一个画面开始'}
      info="工程会保存时间线、字幕、声音和画面设置，素材由当前工作区共享。">
      {!archived&&<div className="row"><button className="btn" onClick={()=>open('analyze')}>智能粗剪</button><button className="btn primary" onClick={()=>setDialog('new')}>新建剪辑工程</button></div>}</Empty>:
    <div className="row grow fm-body">
      <div className="grow scroll fm-cards">
        {cards.map(f=>{
          const a=preview(f),picked=selected.includes(f.id)
          const hue=175+(Number.parseInt(f.id.slice(-2),16)||0)%88
          const editable=!f.damaged&&!archived
          return <div className={'fm-card '+(f.id===current?.id?'is-current':'')} key={f.id}>
            <button className="fm-open" aria-description={editable?'双击或按回车打开':undefined}
              {...itemActions('project',f.id===current?.id,()=>focusOn(f.id),()=>{if(editable)film(f.id)})}>
              <span className="fm-thumb" title={f.name}>
                <span className="fm-placeholder" aria-hidden="true"
                  style={{background:'linear-gradient(128deg,hsl('+hue+' 32% 22%),hsl('+(hue+17)+' 38% 32%))'}}>
                  <Video/><span className="ellipsis">{f.damaged?'工程待读取':a?.title||(!f.items?'空工程':'无画面封面')}</span>
                  {!f.damaged&&<small>{f.width} × {f.height} · {f.fps} fps</small>}
                </span>
                {a&&<img alt="" key={a.id+String(expanded===f.id)} src={expanded===f.id?pic(a.id):api.url?.('poster',a.id)}
                  loading="lazy" onError={e=>{e.currentTarget.style.visibility='hidden'}}/>}<time>{clock(f.duration)}</time>
              </span>
              <span className="bar"><strong className="ellipsis">{f.name}</strong>
                {!!lost(f).length&&<small className="negative">失效</small>}</span>
              <small>{date(f.updated,true)} · {f.items} 片段</small>
            </button>
            {editable&&f.items>0&&<button aria-pressed={picked} aria-label={'选择工程 '+f.name} className={'fm-select '+(picked?'selected':'')}
              onClick={()=>choose(picked?selected.filter(id=>id!==f.id):[...selected,f.id])}>{picked&&<Check/>}</button>}
          </div>
        })}
      </div>
      {current&&<aside className="fm-info scroll">
        <div className="bar"><h3 className="ellipsis">{current.name}</h3>
          {!archived&&!current.damaged&&<IconButton title="修改工程名称" onClick={()=>duplicate(current,true)}><Pencil/></IconButton>}</div>
        <div className="fm-meta"><strong>{current.width} × {current.height}</strong><small>{current.fps} fps · {clock(current.duration,true)}</small>
          <small>版本 {current.revision} · {current.sources.length} 个源文件</small></div>
        {current.note&&<small className="selectable">{current.note}</small>}
        {current.damaged?<Notice>工程文件无法读取，请尝试恢复历史版本。</Notice>:<>
          {!!lost(current).length&&<Notice>有 {lost(current).length} 项素材失效。可在剪辑中重新关联。</Notice>}
          {!archived&&<>
            <button className="btn small" aria-expanded={expanded===current.id} onClick={()=>toggle(expanded===current.id?undefined:current.id)}>
              {expanded===current.id?'收起时间线':'展开时间线'}</button>
            {expanded===current.id&&<ProjectSummary key={current.id+current.revision} card={current}/>}
            <button className="btn primary" onClick={()=>film(current.id)}><Clapperboard/>打开工程</button>
            <button className="btn" onClick={()=>duplicate(current)}><Copy/>复制工程</button>
            <button className="btn" onClick={()=>packageFilm(current.id)}><Bundle/>打包工程与素材</button>
          </>}
          <button className="btn flat" onClick={()=>archive(current)}>{archived?<ArchiveRestore/>:<Archive/>}{archived?'恢复工程':'归档工程'}</button>
        </>}
        <button className="btn flat" onClick={()=>setDialog(current)}><History/>历史版本</button>
      </aside>}
    </div>}
    <footer className="bar"><small>工程保存在工作区的 projects 目录</small>
      <button className="link" onClick={()=>act('reveal',{kind:'exports'})}><FolderOpen/>打开成片目录</button></footer>
    {dialog==='new'?<CreateFilm close={()=>setDialog(undefined)}/>:Array.isArray(dialog)?
      <Output films={dialog} close={()=>setDialog(undefined)}/>:dialog?<Versions {...dialog} close={()=>setDialog(undefined)}/>:null}
  </div>
}
