import {isPicture,type FilmCard} from '../../../packages/studio/model'
import {useEffect,useLayoutEffect,useMemo,useRef,useState} from 'react'
import {itemActions} from './item-actions'
import {Archive,ArrowDownToLine,ArrowUpRight,ChevronLeft,ChevronRight,Clapperboard,
  Ellipsis,FileVideo2,Filter,Folder,FolderOpen,FolderPlus,Grid2X2,Heart,Inbox,Layers3,Link2Off,List,Music2,
  PanelLeft,PenLine,Plus,RefreshCw,RotateCcw,Scissors,Search,Trash2,Upload,X} from 'lucide-react'
import {Checkbox,bytes,Choice,useWindowKeydown,clock,date,desk,Empty,IconButton,MediaView,num,pic,Select,triggerDialog,
  type Asset,type Project} from './common'

type Group='all'|'raw'|'clip'|'favorite'|'trash'|'missing'
const categories=[['all','全部素材',Layers3],['raw','原始素材',Folder],['clip','个人素材',Clapperboard],['favorite','我的收藏',Heart],['missing','需要定位',Link2Off],['trash','回收站',Trash2]] as const
const groupName=(k:Group)=>categories.find(([id])=>id===k)![1]
const isGroup=(a:Asset,k:Group)=>k==='trash'?!!a.trashed:k==='missing'?!!a.missing:
  !a.trashed&&(k==='all'||k===a.kind||k==='favorite'&&a.favorite)
export const modeName={original:'原始画面',repair:'局部修复',crop:'裁剪画面'}
function ProjectRow({entry:p,active,enter}:{entry:Project;active:boolean;enter:()=>void}){
  const {act,ask,selectProject}=desk()
  const [menu,setMenu]=useState(false)
  const change=async(op:string)=>{
    setMenu(false)
    const name=await ask(op==='delete'?{title:'删除项目「'+p.name+'」',description:'只移除项目中的引用，素材仍将保留在共享库。',danger:true,accept:'删除项目'}:{title:'重命名项目',value:p.name})
    if(!name)return
    await act('project',{op,id:p.id,name})
    if(active&&op==='delete')selectProject('')
  }
  return <div className={'project-item '+(active?'current':'')} onBlur={e=>{if(!e.currentTarget.contains(e.relatedTarget))setMenu(false)}}>
    <button onClick={enter} title={p.name}><Folder/><span className="ellipsis grow">{p.name}</span><small>{p.count??p.assets.length}</small></button>
    <button className="more" title="项目选项" onClick={()=>setMenu(!menu)}><Ellipsis/></button>
    {menu&&<div className="pop"><button onClick={()=>change('rename')}><PenLine/>重命名</button><button className="negative" onClick={()=>change('delete')}><Trash2/>删除项目</button></div>}
  </div>
}
function Cover({asset:a}:{asset:Asset}){
  const [err,setErr]=useState(false)
  return <div className={'cover '+(!a.width?'music':'')}>
    {a.missing?<Link2Off/>:a.trashed?<Archive/>:a.width?<>{err?<FileVideo2/>:<img alt="" loading="lazy" src={pic(a.id)} onError={()=>setErr(true)}/>}</>:<Music2/>}
    <span className="duration">{clock(a.duration)}</span>
    {a.missing?<span className="kind warn">文件失效</span>:a.kind==='clip'?<span className="kind clip">片段</span>:!!a.bvid&&!!a.page&&a.page>1&&<span className="kind">P{a.page}</span>}
  </div>
}
function Rename({a,close}:{a:Asset;close:()=>void}){
  const {act,lib}=desk()
  const [fields,set]=useState({title:a.title,category:a.topic,sub:a.sub||''})
  const save=async()=>{
    if(!fields.title||!fields.category)return
    const ok=await act('asset',{id:a.id,op:'rename',...fields},'已更新名称和分类')
    if(ok!==undefined)close()
  }
  return <div className="shade"><div className="modal" role="dialog" aria-label="修改素材" onKeyDown={e=>triggerDialog(e,save)}>
    <h2>修改名称与分类</h2><p>对应的文件和目录会同步调整，项目引用保留。</p>
    <label className="field">素材名称<input autoFocus value={fields.title} onChange={e=>set({...fields,title:e.target.value})}/></label>
    <div className="row">
      <label className="field grow">一级分类<input list="library-topics" value={fields.category} onChange={e=>set({...fields,category:e.target.value})}/></label>
      <label className="field grow">二级分类<input placeholder="可选" value={fields.sub} onChange={e=>set({...fields,sub:e.target.value})}/></label>
    </div>
    <datalist id="library-topics">{[...new Set(lib.assets.map(a=>a.topic))].map(t=><option key={t} value={t}/>)}</datalist>
    <footer className="row end"><button className="btn" onClick={close}>取消</button><button disabled={!fields.title||!fields.category} className="btn primary" onClick={save}>保存修改</button></footer>
  </div></div>
}
function Details({a:summary,back,previous,next}:{a:Asset;back:()=>void;previous?:()=>void;next?:()=>void}){
  const {act,lib,ask,edit,view,app,film,analyze,batch}=desk()
  const [detail,setDetail]=useState<Pick<Asset,'id'|'description'|'comments'>>()
  useEffect(()=>{
    let cancelled=false
    void act<Pick<Asset,'id'|'description'|'comments'>>('catalog.detail',{id:summary.id})
      .then(full=>{if(!cancelled&&full?.id===summary.id)setDetail(full)})
    return ()=>{cancelled=true}
  },[summary,act])
  const a=detail?.id===summary.id?{...summary,...detail}:summary
  const [rename,setRename]=useState(false)
  const [add,setAdd]=useState(false)
  const [note,setNote]=useState<'about'|'comments'|'projects'>('about')
  const {clip}=a
  const raw=clip&&lib.assets.find(v=>v.id===clip.source)
  const references=lib.assets.filter(v=>v.clip?.source===a.id&&!v.trashed)
  const projects=lib.projects.filter(p=>p.assets.includes(a.id))
  const mod=async(op:string)=>{
    if(op==='purge'){
      if(!await ask({title:'永久删除「'+a.title+'」',description:'将永久删除回收站中的文件和记录，无法撤销。仍被工程、历史、片段或素材项目引用的文件会保留。',danger:true,accept:'永久删除'}))return
      if(await act('trash.purge',{id:a.id,trashed:a.trashed},'已永久删除'))back()
      return
    }
    if(op==='trash'||op==='forget'){
      const cards=await act<FilmCard[]>('studio.list')
      if(!cards)return
      const films=cards.filter(f=>f.sources.includes(a.id))
      const note=films.length?'\n'+films.length+' 个剪辑工程引用此文件，包括「'+films[0].name+'」。重新关联前，将无法完整预览或导出。':''
      if(op==='trash'&&!await ask({title:'移入回收站',description:'「'+a.title+'」被 '+projects.length+' 个项目和 '+references.length+' 个片段引用。放入回收站后可恢复，关联片段仍能播放。'+note,accept:'移入回收站',danger:true}))return
      if(op==='forget'&&!await ask({title:'移除失效记录',description:'移除后将无法通过此记录找回素材，'+references.length+' 个关联片段可能无法重剪。'+note,accept:'移除记录',danger:true}))return
    }
    if(await act('asset',{id:a.id,op},'素材已更新')!==undefined&&op!=='favorite')back()
  }
  useWindowKeydown(e=>{
    if(app!=='library'||e.key!=='Escape'||e.defaultPrevented||document.fullscreenElement||document.querySelector('.desktop>.shade'))return
    if(rename)setRename(false);else if(add)setAdd(false);else back()
  })
  const create=async()=>{
    const name=await ask({title:'新建项目',value:'',accept:'新建并添加'})
    if(!name)return
    const id=await act<string>('project',{op:'create',name})
    if(id)await act('project',{op:'add',id,asset:a.id},'已加入项目')
  }
  return <div className="details col">
    <div className="detail-top row">
      <button className="btn flat" onClick={back}><ChevronLeft/>返回素材库</button>
      <span className="vline"/><span className="ellipsis grow">{a.title}</span>
      <IconButton title="上一条" onClick={previous} disabled={!previous}><ChevronLeft/></IconButton>
      <IconButton title="下一条" onClick={next} disabled={!next}><ChevronRight/></IconButton>
    </div>
    <div className="detail-body grow">
      <div className="detail-preview col">
        <div className="detail-media grow">
          {a.missing?<Empty icon={<Link2Off/>} title={a.trashed?'回收站中的文件已失效':'文件已移动或内容有变化'}
            info={a.trashed?'选择内容相同的文件，校验后会复制回回收站。需要使用时再恢复素材。':'重新选择相同的文件，校验通过后会复制到原位置。'}>
            <button className="btn primary" onClick={()=>act('reconnect',{id:a.id})}>重新定位</button>
            <button className="link" onClick={()=>mod('forget')}>移除失效记录</button></Empty>:
          a.trashed?<Empty icon={<Trash2/>} title="此素材已移入回收站" info="恢复后可以继续播放或重剪。"><button className="btn primary" onClick={()=>mod('restore')}><RotateCcw/>恢复素材</button>
            <button className="btn negative" onClick={()=>mod('purge')}><Trash2/>永久删除</button></Empty>:
          <MediaView key={a.id} asset={a}/>}
        </div>
        {!a.trashed&&!a.missing&&<div className="detail-actions row wrap">
          <IconButton title={a.favorite?'取消收藏':'收藏'} onClick={()=>mod('favorite')}><Heart fill={a.favorite?'#ef4f6d':'none'} color={a.favorite?'#ef4f6d':undefined}/></IconButton>
          <IconButton title="修改名称与分类" onClick={()=>setRename(true)}><PenLine/></IconButton>
          <IconButton title="定位文件" onClick={()=>act('reveal',{id:a.id})}><FolderOpen/></IconButton>
          <IconButton title="移入回收站" onClick={()=>mod('trash')} css="negative"><Trash2/></IconButton>
          <div className="spacer"/>
          <button className="btn" onClick={()=>setNote('projects')}><FolderPlus/>加入项目</button>
          <button className="btn tinted" onClick={()=>film(undefined,a)}>加入时间线</button>
          <button className="btn" onClick={()=>analyze(a.id)}>智能分析</button>
          <button className="btn" onClick={()=>batch([a.id])}>批量处理</button>
          {!!a.width&&!isPicture(a.file)&&(clip||a.kind==='raw')&&<button className="btn primary" onClick={()=>edit(a)}><Scissors/>{clip?'重剪':'去剪辑'}</button>}
        </div>}
      </div>
      <aside className="inspector col">
        <header>
          <h2 className="selectable">{a.title}</h2>
          <p className="tame">{[a.author,a.site,a.bvid,a.page&&'P'+a.page].filter(Boolean).join(' · ')}</p>
          {a.url&&<button className="link" onClick={()=>act('external',{url:a.url})}>查看作品页面<ArrowUpRight/></button>}
        </header>
        <div className="detail-tabs">
          <button className={note==='about'?'selected':''} onClick={()=>setNote('about')}>信息</button>
          <button className={note==='comments'?'selected':''} onClick={()=>setNote('comments')}>评论 {a.comments?.length||0}</button>
          <button className={note==='projects'?'selected':''} onClick={()=>setNote('projects')}>项目 {projects.length}</button>
        </div>
        <div className="detail-info selectable scroll grow">
          {note==='about'&&<>
            {clip&&<div className="origin"><div><Scissors/>{modeName[clip.mode]} · {clock(clip.start)} — {clock(clip.end)}</div>
              {raw&&!raw.trashed?<button className="link ellipsis" title={raw.title} onClick={()=>view(raw)}>打开原片 <ChevronRight/></button>:<small>原片不可用</small>}</div>}
            <dl>{[
              ['分类',a.topic+(a.sub?' / '+a.sub:'')],['时长',clock(a.duration,true)],['规格',[(a.width?a.width+' × '+a.height:'音频'),a.codec?.toUpperCase(),a.fps?+a.fps.toFixed(2)+' fps':''].filter(Boolean).join(' · ')],
              ['大小',bytes(a.size)],['入库',date(a.created,true)],['发布',date(a.published)],['播放',a.views?num(a.views):''],['点赞',a.likes?num(a.likes):''],['文件',a.file]
            ].map(([key,v])=>v&&<div key={key}><dt>{key}</dt><dd>{v}</dd></div>)}</dl>
            {!!references.length&&<><h4>来源于此的片段</h4>{references.map(v=><button key={v.id} className="link related" onClick={()=>view(v)}><Clapperboard/>{v.title}</button>)}</>}
            {a.note&&<><h4>素材解读</h4><p>{a.note}</p></>}{a.description&&<><h4>作品简介</h4><p>{a.description}</p></>}
          </>}
          {note==='comments'&&(a.comments?.length?a.comments.map((c,i)=><article className="comment" key={i}><div className="bar"><b>{c.name}</b><small>{c.likes?num(c.likes)+' 赞':''}</small></div><p>{c.text}</p>{c.date&&<small>{c.date}</small>}</article>):<Empty title="暂无评论" info="对接 B 站后，新下载的作品会尝试保留公开评论。"/>)}
          {note==='projects'&&<>
            <p className="tame">选择要引用这条素材的项目，原文件保持一份。</p>
            {lib.projects.map(p=><label key={p.id} className="project-check row"><Checkbox disabled={!!a.trashed||!!lib.next}
              checked={p.assets.includes(a.id)} change={next=>act('project',{op:next?'add':'remove',id:p.id,asset:a.id})}/><Folder/>{p.name}</label>)}
            <button disabled={!!a.trashed} className="btn small" onClick={create}><Plus/>新建项目</button>
          </>}
        </div>
      </aside>
    </div>
    {rename&&<Rename a={a} close={()=>setRename(false)}/>}
  </div>
}
export function Library({start}:{start:{asset?:string;kind?:Asset['kind'];seq:number}}){
  const {lib,project,selectProject,act,ask,open,openLocal,settings,edit,task,produce}=desk()
  const [selected,setSelected]=useState(start.asset)
  const [highlight,highlightAsset]=useState<string>()
  const list=useRef<HTMLDivElement>(null)
  const scroll=useRef(0)
  const restore=useRef(false)
  const [group,setGroup]=useState<Group>(start.kind||'all')
  const [query,setQuery]=useState('')
  const [filters,setFilters]=useState(false)
  const [showSide,setSide]=useState(true)
  const [layout,setLayout]=useState('grid')
  const [sort,setSort]=useState('newest')
  const [page,setPage]=useState(0)
  const [site,setSite]=useState(''),[topic,setTopic]=useState(''),[author,setAuthor]=useState('')
  const [from,setFrom]=useState(''),[to,setTo]=useState('')
  const clear=()=>{setSite('');setTopic('');setQuery('');setAuthor('');setFrom('');setTo('')}
  const active=lib.projects.find(p=>p.id===project)
  useEffect(()=>{
    if(!start.seq)return
    setGroup(start.kind||'all');setSelected(start.asset);clear()
    if(!start.asset&&start.kind)selectProject('')
  },[start.seq])
  const pick=(v:Group,p='')=>{clear();setGroup(v);selectProject(p);setSelected(undefined)}
  const all=lib.assets
  const pool=useMemo(()=>{
    const selectedIds=active&&new Set(active.assets)
    return all.filter(a=>isGroup(a,group)&&(!selectedIds||selectedIds.has(a.id)))
  },[all,group,active?.assets])
  const filtered=useMemo(()=>{
    const term=query.trim().toLowerCase()
    return pool.filter(a=>(!site||a.site===site)&&(!topic||[a.topic,a.sub].filter(Boolean).join(' / ')===topic)
      &&(!author||a.author===author)&&(!from||date(a.created)>=from)&&(!to||date(a.created)<=to)
      &&(!term||[a.title,a.author,a.bvid,a.topic,a.sub,a.note].join(' ').toLowerCase().includes(term)))
      .sort((a,b)=>sort==='newest'?(b.trashed||b.created)-(a.trashed||a.created):sort==='oldest'?a.created-b.created:sort==='duration'?b.duration-a.duration:sort==='views'?(b.views||0)-(a.views||0):a.title.localeCompare(b.title,'zh-CN'))
  },[pool,site,topic,author,from,to,query,sort])
  const footage=filtered.filter(a=>a.width&&!a.trashed&&!a.missing&&!a.hashMismatch).slice(0,10).map(a=>a.id)
  const pageSize=120,pages=Math.ceil(filtered.length/pageSize),current=Math.max(0,Math.min(page,pages-1))
  useEffect(()=>{setPage(0);highlightAsset(undefined)},[project,group,sort,site,topic,query,author,from,to,start.seq])
  const match=all.find(a=>a.id===selected)
  const at=filtered.findIndex(a=>a.id===selected)
  const inspect=(id:string)=>{
    scroll.current=list.current?.scrollTop||0
    setSelected(id)
  }
  const back=()=>{
    if(at>=0){
      setPage(Math.floor(at/pageSize))
      highlightAsset(selected)
      restore.current=true
    }
    setSelected(undefined)
  }
  useLayoutEffect(()=>{
    if(!restore.current||!list.current||selected)return
    restore.current=false
    list.current.scrollTop=scroll.current
    const card=list.current.querySelector<HTMLButtonElement>('.open-asset[aria-pressed=true]')
    card?.focus({preventScroll:true})
    card?.scrollIntoView({block:'nearest'})
  },[selected])
  const addProject=async()=>{
    const name=await ask({title:'新建项目',value:'',description:'项目引用共享库中的原片和片段。选中项目后，导入、下载和导出的素材会自动加入该项目。',accept:'新建'})
    if(!name)return
    const id=await act<string>('project',{op:'create',name})
    if(id)pick('all',id)
  }
  const scan=async()=>{const j=await act('scan');if(j)task(j)}
  if(match)return <Details key={match.id} a={match} back={back} previous={at>0?()=>setSelected(filtered[at-1].id):undefined}
    next={at>=0&&at<filtered.length-1?()=>setSelected(filtered[at+1].id):undefined}/>
  const filter=(label:string,value:string,change:(n:string)=>void,values:string[])=> <Select label={label} value={value} change={change}>
    <option value="">全部{label}</option>{[...new Set(values.filter(Boolean))].sort().map(t=><option key={t} value={t}>{t}</option>)}</Select>
  const narrowed=!!(site||topic||query||from||to||author)
  return <div className="library-layout">
    {showSide&&<aside className="library-side col">
      <div className="scroll grow">
        <h4>素材</h4>
        {categories.map(([key,label,Icon])=>{
          const count=all.filter(a=>isGroup(a,key)).length
          return key==='missing'&&!count?null:<button key={key} className={(!project&&group===key?'current ':'')+'lib-link '+key} onClick={()=>pick(key)}><Icon/><span className="grow">{label}</span><small>{count}</small></button>
        })}
        <div className="side-section bar"><h4>项目</h4><IconButton title="新建项目" onClick={addProject}><Plus/></IconButton></div>
        {!lib.projects.length&&<button className="lib-link subtle" onClick={addProject}><FolderPlus/>新建项目</button>}
        {lib.projects.map(p=><ProjectRow key={p.id} entry={p} active={project===p.id} enter={()=>pick('all',p.id)}/>)}
      </div>
      <div className="lib-status">
        <button title={lib.workspace} onClick={()=>act('reveal')}><FolderOpen/>{lib.workspace.split('/').at(-1)}</button>
        <small>在用 {bytes(lib.totals.size)} · 可用 {bytes(lib.free)}</small>
      </div>
    </aside>}
    <div className="library-main col grow">
      <div className="lib-head row">
        <IconButton title="显示或隐藏侧栏" onClick={()=>setSide(!showSide)}><PanelLeft/></IconButton>
        <h1 className="ellipsis">{active?.name||groupName(group)}</h1><small className="lib-total">{lib.next?'载入中…':filtered.length+' 项'}</small>
        <div className="spacer"/>
        <label className="search"><Search/><input aria-label="搜索素材" placeholder="搜索标题、作者或 BV 号" value={query} onChange={e=>setQuery(e.target.value)}/>{query&&<button title="清除搜索" onClick={()=>setQuery('')}><X/></button>}</label>
        <button className="btn tinted lib-produce" title="按当前排序选入前十条可用画面" aria-label="制作视频" onClick={()=>produce(undefined,undefined,footage)}><Clapperboard/><span>制作视频</span></button>
        <button className="btn primary" onClick={()=>openLocal()}><Plus/>导入素材</button>
      </div>
      <div className="lib-toolbar bar">
        <div className="row small-gap">
          <button className={'btn small '+(filters||narrowed?'tinted':'flat')} onClick={()=>setFilters(!filters)}><Filter/>筛选</button>
          <Select css="sort" label="排序" value={sort} change={setSort}><option value="newest">最新入库</option><option value="oldest">最早入库</option><option value="duration">时长最长</option><option value="views">播放最多</option><option value="name">名称排序</option></Select>
          {narrowed&&<button className="link" onClick={clear}>清空条件</button>}
        </div>
        <div className="row small-gap">
          <IconButton title="扫描素材库" onClick={scan}><RefreshCw/></IconButton>
          <IconButton title="在文件管理器中打开" onClick={()=>act('reveal',{kind:group})}><FolderOpen/></IconButton>
          <span className="vline"/>
          <Choice label="视图" value={layout} change={setLayout} items={[['grid',<Grid2X2 aria-label="网格" key="grid"/>],['list',<List aria-label="列表" key="list"/>]]}/>
        </div>
      </div>
      {filters&&<div className="lib-filters row wrap">
        {filter('平台',site,setSite,pool.map(a=>a.site))}
        {filter('分类',topic,setTopic,pool.map(a=>[a.topic,a.sub].filter(Boolean).join(' / ')))}
        {filter('作者',author,setAuthor,pool.map(a=>a.author||''))}
        <label className="row small-gap"><small>入库</small><input type="date" aria-label="起始日期" value={from} onChange={e=>setFrom(e.target.value)}/><small>至</small><input type="date" aria-label="结束日期" value={to} onChange={e=>setTo(e.target.value)}/></label>
      </div>}
      {pages>1&&<div className="row center small-gap">
        {pages>5&&<button className="link" disabled={!current} onClick={()=>setPage(0)}>首页</button>}
        <button className="btn small" disabled={!current} onClick={()=>setPage(current-1)}>上一页</button>
        <small>第 {current+1} / {pages} 页</small>
        <button className="btn small" disabled={current+1===pages} onClick={()=>setPage(current+1)}>下一页</button>
        {pages>5&&<button className="link" disabled={current+1===pages} onClick={()=>setPage(pages-1)}>末页</button>}
      </div>}
      <div className="asset-list scroll grow" key={current} ref={list} onClick={e=>{
        if(!(e.target as Element).closest('.asset-card'))highlightAsset(undefined)
      }}>
        {!filtered.length&&lib.next?<Empty title="正在载入素材和项目…"/>:!filtered.length?<Empty icon={group==='trash'?<Trash2/>:group==='favorite'?<Heart/>:group==='clip'?<Scissors/>:<Inbox/>}
          title={narrowed?'没有符合条件的素材':active?'项目还没有素材':group==='clip'?'剪好的片段会保存在这里':group==='trash'?'回收站是空的':group==='favorite'?'还没有收藏':'添加第一条素材'}
          info={narrowed?'调整关键词或筛选条件后再试。':active?'可以从素材详情中添加到此项目，也可以直接导入或下载。':group==='trash'?'移入回收站的文件可以在这里恢复。':group==='favorite'?'在封面右上角点爱心，随时找回喜欢的画面。':group==='clip'?'选择一条原片，在视频处理中设置入点和出点。':'从本机导入，粘贴一个作品链接，或请 Agent 帮你搜索。'}>
          {narrowed?<button className="btn" onClick={clear}>清除筛选</button>:group==='trash'||group==='favorite'||group==='clip'?<button className="btn" onClick={()=>pick('raw')}>打开原始素材</button>:
            <div className="row wrap center">
              <button className="btn primary" onClick={()=>openLocal()}><Upload/>导入本地文件</button>
              <button className="btn" onClick={()=>open('download')}><ArrowDownToLine/>粘贴链接</button>
              {lib.legacy>0&&<button className="link" onClick={()=>settings('storage')}>导入旧库 {lib.legacy} 项</button>}
              {active&&<button className="link" onClick={()=>pick('all')}>查看所有素材</button>}
            </div>}
        </Empty>:<div className={'assets '+layout}>
          {filtered.slice(current*pageSize,(current+1)*pageSize).map(a=><div className="asset-card" key={a.id} data-id={a.id}>
            <button className="open-asset" title={a.title} aria-label={'查看 '+a.title} aria-description="双击或按回车打开"
              {...itemActions('asset',highlight===a.id,()=>highlightAsset(a.id),()=>inspect(a.id),()=>highlightAsset(undefined))}>
              <Cover asset={a}/>
              <div className="asset-text"><div className="ellipsis card-title">{a.title}</div>
                <div className="row small-gap meta"><span className={'site-dot '+(a.kind==='clip'?'personal':a.site==='B站'?'bili':'local')}/><span className="ellipsis">{[a.kind==='clip'?a.topic:a.site,a.kind==='clip'?a.sub||modeName[a.clip?.mode||'original']:a.author||a.topic].filter(Boolean).join(' · ')}</span></div>
              </div>
              {layout==='list'&&<><small>{a.width?a.width+' × '+a.height:'音频'}</small><small>{bytes(a.size)}</small><small>{date(a.created)}</small></>}
            </button>
            {!a.trashed&&!a.missing&&<div className={'asset-actions '+(a.favorite?'fav':'')}>
              <IconButton title={a.favorite?'取消收藏':'收藏'} onClick={()=>act('asset',{op:'favorite',id:a.id})}><Heart fill={a.favorite?'#ff5e72':'none'}/></IconButton>
              {!!a.width&&!isPicture(a.file)&&(a.kind==='raw'||a.clip)&&<IconButton title={a.clip?'重剪':'去剪辑'} onClick={()=>edit(a)}><Scissors/></IconButton>}
            </div>}
          </div>)}
        </div>}
      </div>
    </div>
  </div>
}
