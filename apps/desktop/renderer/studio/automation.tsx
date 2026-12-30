import {useEffect,useRef,useState} from 'react'
import {ArrowRight,Bookmark,Boxes,Check,CheckCheck,Clapperboard,FileVideo2,Focus,Layers,Music2,Play,Plus,ScanSearch,Search,SlidersHorizontal,Sparkles,Trash2,Upload} from 'lucide-react'
import {api,clock,desk,Empty,IconButton,Player,mediaUrl,Notice,pic,running,Select,Spinner,type Asset,type Job} from '../common'
import {defaultBrief,defaultsBatch,isPicture,kindOf,matchPattern,type AnalysisCard,type BatchSpec,type Brief,type Film,type Hit,type Insight,type RoughPlan} from '../../../../packages/studio/model'
import {Box,CropBox,NumberBox,Pick,Sizes,Tick,TimeField,useShelf} from './fields'
import {devices,codecs} from './output'
import {fits} from './inspector'
import {Transcript,type SpeechDraft} from './transcript'

const actions={video:'视频转码',audio:'提取音频',cover:'生成封面',organize:'改名与分类',shots:'镜头切分',analyze:'智能分析'}
const formats={aac:codecs.aac,mp3:codecs.mp3,wav:codecs.wav}
const movies={h264:codecs.h264,hevc:codecs.hevc}
type BulkStart={ids?:string[];seq:number}
function Sources({ids,choose,focus,inspect,cards}:{ids:string[];choose:(v:string[])=>void;focus?:string;inspect?:(a:Asset)=>void;cards?:AnalysisCard[]}){
  const {lib,openLocal,project}=desk()
  const [folder,filter]=useState(''),[query,set]=useState('')
  const group=lib.projects.find(p=>p.id===project)
  const rows=lib.assets.filter(a=>!a.missing&&!a.trashed&&(!folder||a.kind===folder||folder==='project'&&group?.assets.includes(a.id)
    ||folder===kindOf(a)||folder==='selected'&&ids.includes(a.id)||folder==='analysed'&&cards?.some(c=>c.asset===a.id))&&
    (a.title+' '+a.topic+' '+a.sub).toLowerCase().includes(query.trim().toLowerCase()))
  const toggle=(id:string)=>choose(ids.includes(id)?ids.filter(v=>v!==id):[...ids,id])
  const all=rows.length&&rows.every(a=>ids.includes(a.id))
  return <aside className="collect-sources col">
    <header className="bar"><h3>素材</h3><button className="link" onClick={()=>openLocal()}><Upload/>导入</button></header>
    <div className="source-search row small-gap"><label className="m-search grow"><Search/><input aria-label="搜索处理素材" placeholder="搜索素材" value={query} onChange={e=>set(e.target.value)}/></label>
      <Select label="选择范围" value={folder} change={filter}>
        <option value="">全部</option><option value="selected">已选</option>
        {cards&&<option value="analysed">已分析</option>}
        {group&&<option value="project">本项目</option>}
        <option value="raw">原片</option><option value="clip">个人</option><option value="video">视频</option><option value="image">图片</option><option value="audio">音频</option>
      </Select></div>
    <div className="bar source-check"><button className="link" onClick={()=>choose(all?ids.filter(id=>!rows.some(a=>a.id===id)):[...new Set([...ids,...rows.map(a=>a.id)])])}>
      <CheckCheck/>{all?'取消全选':'全选'} · {rows.length}</button><button disabled={!ids.length} onClick={()=>choose([])}><small>已选 {ids.length}　清空</small></button></div>
    <div className="scroll grow">
      {!rows.length&&<Empty icon={<FileVideo2/>} title="没有可选的素材"/>}
      {rows.map(a=>{
        const found=cards?.find(c=>c.asset===a.id)
        return <div key={a.id} className={'pick-source row '+(a.id===focus?'active':'')+(ids.includes(a.id)?' checked':'')} data-source={a.id}>
          <input type="checkbox" checked={ids.includes(a.id)} onChange={()=>toggle(a.id)} aria-label={'勾选 '+a.title}/>
          <button className="grow" onClick={()=>inspect?inspect(a):toggle(a.id)} title={a.title}>
            {a.width?<img loading="lazy" src={pic(a.id)}/>:<Music2/>}
            <div className="grow col">
              <b className="ellipsis">{a.title}</b>
              <small className="ellipsis">{found?found.clips+' 镜头 · '+found.captions+' 字幕':(isPicture(a.file)?'图片':clock(a.duration))+'　'+a.topic}</small>
            </div>
          </button>
        </div>
      })}
    </div>
  </aside>
}
function Detection({s,patch}:{s:BatchSpec;patch:(p:Partial<BatchSpec>)=>void}){
  return <>
    <Tick label="画面标签与中文语义检索" value={s.vision} set={vision=>patch({vision})}/>
    <Tick label="识别语音与字幕时间轴" value={s.voice} set={voice=>patch({voice})}/>
    <Tick label="强制重新分析" value={!!s.force} set={force=>patch({force})}/>
    <NumberBox label="切镜阈值" min={3} max={95} slide value={s.threshold} set={threshold=>patch({threshold})}/>
    <small>数值越低，识别出的切点越多。计算在本机完成。</small>
  </>
}
export function Batch({start}:{start:BulkStart}){
  const {data,lib,act,toast,task,ask,analyze}=desk()
  const [s,set]=useState<BatchSpec>({...defaultsBatch(),ids:start.ids||[]})
  const [name,saved]=useState(''),[busy,wait]=useState(false)
  const shelf=useShelf<BatchSpec>('recipes')
  const patch=(p:Partial<BatchSpec>)=>set(old=>({...old,...p}))
  useEffect(()=>{if(start.ids)patch({ids:start.ids})},[start.seq])
  const audio=s.action==='audio',video=s.action==='video'||s.action==='shots',organize=s.action==='organize',detect=s.action==='analyze'
  const assets=s.ids.map(id=>lib.assets.find(a=>a.id===id)).filter(a=>a&&!a.missing&&!a.trashed) as Asset[]
  const invalid=assets.filter(a=>audio?!a.audio:video||s.action==='cover'?!a.width:false)
  const save=async()=>{
    const next=await ask({title:'保存批处理配方',value:name||actions[s.action],accept:'保存'})
    if(next){shelf.put(next,{...s,ids:[],selection:undefined});saved(next);toast('已保存配方')}
  }
  const submit=async()=>{
    if(organize&&!await ask({title:'整理库中的文件',description:'将修改 '+assets.length+' 个文件的名称和分类。文件内容和工程引用保持不变，遇到重名会停止该项。',accept:'确认整理'}))return
    wait(true)
    try{
      const jobs=await act<Job[]>('studio.batch',{spec:{...s,ids:assets.map(a=>a.id)}})
      if(jobs?.length){toast('已加入 '+jobs.length+' 个任务');task(jobs[0])}
    }finally{wait(false)}
  }
  return <div className="batch-app collect-app">
    <Sources ids={s.ids} choose={ids=>patch({ids})}/>
    <section className="col batch-main">
      <header className="bar"><h2>批量处理</h2>
        <div className="row small-gap">
          <Select label="保存的配方" value={name} change={v=>{
            saved(v)
            const recipe=shelf.values.find(r=>r.name===v)
            if(recipe)set({...recipe.value,ids:s.ids})
          }}><option value="">选择配方</option>{shelf.values.map(r=><option key={r.name} value={r.name}>{r.name}</option>)}</Select>
          <IconButton title="保存批处理配方" onClick={save}><Bookmark/></IconButton>
          {!!name&&<IconButton title="删除配方" onClick={()=>{shelf.put(name);saved('')}}><Trash2/></IconButton>}
        </div>
      </header>
      <div className="batch-actions">{Object.entries(actions).map(([k,label])=>
        <button className={s.action===k?'selected':''} key={k} onClick={()=>{
          saved('');patch({action:k as BatchSpec['action'],codec:k==='audio'?'mp3':'h264',vision:k==='analyze'&&!!data.env.local?.vision||s.vision,category:k==='organize'?'自动分类':s.category==='自动分类'?'批量处理':s.category})
        }}>{label}</button>)}</div>
      <div className="grow scroll batch-options">
        <div className="batch-form">
          {detect?<Box title="分析设置"><Detection s={s} patch={patch}/></Box>:<>
            <Box title={organize?'文件整理':'个人素材库'}>
              <label className="m-field"><span>分类</span><input aria-label="批处理分类" value={s.category} onChange={e=>patch({category:e.target.value})}/></label>
              {organize&&<button className="link" onClick={()=>patch({category:'自动分类'})}>使用分析结果自动分类</button>}
              <label className="m-field"><span>命名</span><input aria-label="命名规则" value={s.pattern} onChange={e=>patch({pattern:e.target.value})}/></label>
              <div className="row small-gap wrap">{['名称','序号','分类','编号',...(s.action==='shots'?['镜头']:[])].map(k=>
                <button className="btn small flat" key={k} onClick={()=>patch({pattern:s.pattern+'{'+k+'}'})}>{'{'+k+'}'}</button>)}</div>
              {organize&&<small>自动分类需要先生成画面标签。也可直接输入想使用的分类名。</small>}
            </Box>
            {!organize&&<Box title={s.action==='shots'?'镜头提取':'时间范围'}>
              {s.action==='shots'?<>
                <NumberBox label="单条上限" min={1} max={500} value={s.maxShots} set={maxShots=>patch({maxShots})} whole/>
                <Tick label="跳过黑场和疑似模糊画面" value={s.skipPoor} set={skipPoor=>patch({skipPoor})}/>
                <button className="link" onClick={()=>analyze(s.ids[0])}>先检测镜头<ArrowRight/></button>
              </>:<>
                <TimeField label={s.action==='cover'?'封面位置':'从这里开始'} value={s.start} set={start=>patch({start})}/>
                {s.action!=='cover'&&<><TimeField label="截取时长" value={s.duration} set={duration=>patch({duration})}/><small>时长为 0 时保留到结尾。</small></>}
              </>}
            </Box>}
            {(video||s.action==='cover')&&<Box title="画面">
              <Sizes {...s} set={patch} auto/>
              <small>0 表示跟随源文件。只填一个尺寸时按裁剪后的比例计算。</small>
              <Pick label="缩放" value={s.fit} options={fits} set={fit=>patch({fit})}/>
              <CropBox value={s.crop} set={crop=>patch({crop})}/>
            </Box>}
            {video&&<Box title="编码与声音">
              <Pick label="视频编码" value={s.codec==='hevc'?'hevc':'h264'} set={codec=>patch({codec})} options={movies}/>
              <Pick label="设备" value={s.device} set={device=>patch({device})} options={devices}/>
              <NumberBox label="视频码率" min={0} max={250} unit="Mbps" value={s.bitrate} set={bitrate=>patch({bitrate})}/>
              <Tick label="去掉原声" value={s.mute} set={mute=>patch({mute})}/>
              <Tick label="优先无损快剪" value={!!s.quickCut} set={quickCut=>patch({quickCut})}/>
              {s.quickCut&&<small>{s.action==='shots'?'按每个镜头的原始入点截取。':'实际入点为 '+clock(s.start,true)+'。'}
                仅在关键帧对齐且无需改变画面、声音或编码时复制。设备选自动，码率填 0。AAC 片尾可能短约 24 毫秒。其余任务按设置编码，结果可在任务中心查看。</small>}
            </Box>}
            {audio&&<Box title="声音格式"><Pick label="音频编码" value={s.codec as keyof typeof formats} set={codec=>patch({codec})} options={formats}/></Box>}
          </>}
        </div>
        {!!invalid.length&&<Notice>{invalid.length} 项缺少可用的画面或声音，请取消勾选。</Notice>}
        {!!assets.length&&!detect&&<div className="batch-preview"><h4>命名预览</h4>
          {assets.slice(0,6).map((a,n)=><div className="row" key={a.id}><span className="ellipsis grow">{a.title}</span><ArrowRight/><span className="ellipsis grow">{matchPattern(s.pattern,a,n+1,s.category)}</span></div>)}</div>}
      </div>
      <footer className="bar"><small>{organize?'会修改库内文件名和分类':detect?'分析结果仅存于当前工作区':'创建副本，不覆盖原素材'}</small>
        <button className="btn primary" disabled={busy||!assets.length||!!invalid.length} onClick={submit}>{busy?<Spinner/>:<Layers/>}开始处理 · {assets.length}</button></footer>
    </section>
  </div>
}

function Preview({a,region}:{a:Asset;region?:{start:number;end:number}}){
  const ref=useRef<HTMLVideoElement>(null)
  const stopAt=useRef<number|undefined>(undefined)
  const [failed,warn]=useState(false)
  useEffect(()=>{
    const el=ref.current
    if(!el||!region)return
    const play=()=>{
      el.currentTime=region.start/1000
      if(region.end<=region.start){el.pause();return}
      stopAt.current=region.end/1000
      void el.play().catch(()=>{})
    }
    if(el.readyState)play()
    else el.onloadedmetadata=play
    return ()=>{stopAt.current=undefined;el.onloadedmetadata=null;el.pause()}
  },[region])
  const {app}=desk()
  useEffect(()=>{if(app!=='analyze')ref.current?.pause()},[app])
  if(isPicture(a.file)||failed)return <img alt={a.title} src={pic(a.id,region?.start)}/>
  return <Player key={a.id} playsInline controls preload="metadata" ref={ref} src={mediaUrl(a.id)} onError={()=>warn(true)}
    onTimeUpdate={e=>{
      const el=e.currentTarget
      // Stop once for the selected shot or sentence. The native play button
      // must then be able to continue through the rest of the source.
      if(stopAt.current!==undefined&&!el.seeking&&el.currentTime>=stopAt.current){
        stopAt.current=undefined
        el.pause()
      }
    }}/>
}
function Draft({chosen,query}:{chosen:Hit[];query:string}){
  const {act,film}=desk()
  const [b,set]=useState<Brief>(()=>({...defaultBrief(),count:chosen.length||8}))
  const [terms,type]=useState(query)
  const [usePicks,choose]=useState(!!chosen.length)
  const [plan,review]=useState<RoughPlan>()
  const [busy,wait]=useState(false)
  const request=useRef(0)
  const invalidate=()=>{request.current++;review(undefined)}
  const change=(p:Partial<Brief>)=>{set({...b,...p});invalidate()}
  const build=async()=>{
    const serial=++request.current
    review(undefined)
    wait(true)
    const brief={...b,queries:usePicks?[]:terms.split(/[,，\n、]/).map(v=>v.trim()).filter(Boolean),
      chosen:usePicks?chosen.map(({asset,start,end})=>({asset,start,end})):undefined}
    const next=await act<RoughPlan>('studio.plan',{brief})
    if(serial===request.current)review(next)
    wait(false)
  }
  const create=async()=>{
    if(!plan)return
    const result=await act<Film>('studio.create',{film:plan.film})
    if(result){review(undefined);film(result.id)}
  }
  return <div className="draft-maker">
    <div className="stack">
      <h3>用本地镜头生成时间线</h3>
      <small>先分析素材，再按关键词顺序检索。自动选片跳过黑场、模糊和重复镜头。</small>
      {!!chosen.length&&<Tick label={'按勾选顺序使用 '+chosen.length+' 个镜头'} value={usePicks} set={v=>{choose(v);change({count:v?chosen.length:8})}}/>}
      {!usePicks&&<textarea aria-label="镜头关键词" rows={3} placeholder="城市全景，街道人群，江面夜景" value={terms} onChange={e=>{type(e.target.value);invalidate()}}/>}
      <label className="m-field"><span>工程名</span><input aria-label="粗剪工程名" value={b.name} onChange={e=>change({name:e.target.value})}/></label>
      <label className="m-field"><span>开场文字</span><input aria-label="开场文字" placeholder="可选" maxLength={240} value={b.title} onChange={e=>change({title:e.target.value})}/></label>
      <Pick label="画布比例" value={b.ratio} options={{'9:16':'9:16 竖屏','16:9':'16:9 横屏','1:1':'1:1 方形','3:4':'3:4 竖屏','4:3':'4:3 横屏'}} set={ratio=>change({ratio})}/>
      <div className="m-two"><NumberBox label="时长" min={.5} max={3600} step={.5} value={b.seconds} unit="秒" set={seconds=>change({seconds})}/>
        <NumberBox label="镜头" min={1} max={100} value={b.count} set={count=>change({count})} whole/></div>
      <div className="row wrap"><Tick label="去原声" value={b.silent} set={silent=>change({silent})}/>
        <Tick label="淡入淡出" value={b.fade} set={fade=>change({fade})}/>
        <Tick label="带入已有字幕" value={!!b.captions} set={captions=>change({captions})}/></div>
      <button className="btn primary" onClick={build} disabled={busy}>{busy?<Spinner/>:<Sparkles/>}生成选片方案</button>
    </div>
    {!plan?<Empty icon={<Clapperboard/>} title="选片预览" info="先核对镜头与实际时长，再创建独立的剪辑工程。"/>:
      <div className="stack">
        <div className="bar"><b>{plan.shots.length} 个镜头</b><small>{clock(plan.actual,true)} / {b.seconds} 秒</small></div>
        {!!plan.notes.length&&<Notice>{plan.notes.join(' · ')}</Notice>}
        <button className="btn primary" onClick={create}>创建并打开工程<ArrowRight/></button>
        {plan.shots.map((v,k)=><div key={k} className="shot-mini row">
          <img src={pic(v.asset,(v.usedStart+v.usedEnd)/2)}/>
          <div className="col grow"><b className="ellipsis">{k+1}. {v.label}</b><small className="ellipsis">{v.title}</small>
            <small>{clock(v.usedStart,true)} – {clock(v.usedEnd,true)}</small></div>
        </div>)}
      </div>}
  </div>
}
function Hits({hits,chosen,set,play}:{hits:Hit[];chosen:Hit[];set:(v:Hit[])=>void;play:(hit:Hit)=>void}){
  const match=(a:Hit,b:Hit)=>a.start===b.start&&a.asset===b.asset
  const {lib}=desk()
  return <div className="hit-grid">
    {hits.map(v=>{
      const active=chosen.some(row=>match(v,row))
      const a=lib.assets.find(a=>a.id===v.asset)
      return <article key={v.asset+v.start} className={'shot-card '+(active?'selected':'')}>
        <button className="shot-cover" onClick={()=>play(v)} title={'预览 '+v.title}>
          {a?.width?<img loading="lazy" src={pic(v.asset,(v.start+v.end)/2)}/>:<Music2/>}
          <time>{clock(v.start,true).slice(3)} – {clock(v.end,true).slice(3)}</time><Play fill="white"/>
        </button>
        {!!a?.width&&<button className={'fm-select '+(active?'selected':'')} aria-pressed={active} aria-label={'选择镜头 '+v.start}
          onClick={()=>set(active?chosen.filter(x=>!match(x,v)):[...chosen,v])}>{active&&<Check/>}</button>}
        <div className="bar"><strong className="ellipsis">{v.label}</strong>
          {(v.dark||v.blur||v.duplicate)&&<small className="flag">{v.dark?'黑场':v.blur?'疑似模糊':'近似重复'}</small>}</div>
        <small className="ellipsis" title={v.title}>{v.quality!==undefined?'质量 '+Math.round(v.quality*100)+' · ':''}{v.tags.slice(1,3).join(' · ')||v.title}</small>
      </article>
    })}
  </div>
}

export function Analyze({start}:{start:{id?:string;region?:{start:number;end:number};seq:number}}){
  const {app,lib,act,toast,task,batch,ask,data}=desk()
  const [focus,go]=useState<string|undefined>(start.id)
  const [ids,choose]=useState<string[]>(start.id?[start.id]:[])
  const [tab,show]=useState('镜头')
  const [s,config]=useState<BatchSpec>({...defaultsBatch(),vision:!!data.env.local?.vision})
  const [cards,index]=useState<AnalysisCard[]>([])
  const [info,details]=useState<Insight>()
  const [region,seek]=useState<{start:number;end:number}>()
  const drafts=useRef(new Map<string,SpeechDraft>())
  const screen=useRef<HTMLDivElement>(null)
  const [audition,listen]=useState<string>()
  const display=()=>screen.current?.scrollIntoView({block:'nearest'})
  useEffect(()=>{listen(undefined)},[app,tab,focus])
  const [selected,select]=useState<Hit[]>([])
  const [result,hits]=useState<Hit[]>()
  const [query,type]=useState(''),[clean,filter]=useState(false),[unique,dedup]=useState(false)
  const [advanced,options]=useState(false)
  const [limit,limits]=useState(false),[avoidUsed,skip]=useState(false)
  const [direction,orient]=useState<NonNullable<Hit['orientation']>|'all'>('all')
  const [seconds,duration]=useState(0),[quality,minimum]=useState(0)
  const epoch=useRef(0)
  useEffect(()=>{epoch.current++;hits(undefined)},[query,clean,unique,avoidUsed,direction,seconds,quality])
  const [busy,wait]=useState(false)
  const [jobs,submitted]=useState<string[]>([])
  const a=lib.assets.find(v=>v.id===focus&&!v.missing&&!v.trashed)||lib.assets.find(v=>!v.missing&&!v.trashed)
  const progress=lib.jobs.find(j=>jobs.includes(j.id)&&running(j))
  const load=async()=>{const data=await act<AnalysisCard[]>('studio.cards');if(data)index(data)}
  useEffect(()=>{
    if(app!=='analyze')return
    void load()
    return api.listen(({event})=>{if(event==='refresh')void load()})
  },[app])
  useEffect(()=>{if(start.id){go(start.id);choose([start.id]);seek(start.region);show('镜头')}},[start.seq])
  useEffect(()=>{
    let stale=false
    if(!a||!cards.some(v=>v.asset===a.id)){details(undefined);return}
    void act<Insight>('studio.insight',{id:a.id}).then(data=>{if(!stale)details(data)})
    return ()=>{stale=true}
  },[a?.id,cards])
  const scan=async()=>{
    const targets=ids.length?ids:a?[a.id]:[]
    const jobs=await act<Job[]>('studio.batch',{spec:{...s,action:'analyze',ids:targets}})
    if(jobs?.length){submitted(jobs.map(j=>j.id));go(targets[0]);seek(undefined);select([]);show('镜头');options(false)}
  }
  const search=async()=>{
    wait(true)
    const ticket=++epoch.current
    const list=await act<Hit[]>('studio.search',{query,options:{clean,unique,max:150,avoidUsed,
      minDuration:Math.round(seconds*1000),minQuality:quality/100,orientation:direction==='all'?undefined:direction}})
    if(list&&epoch.current===ticket)hits(list)
    wait(false)
  }
  const play=(v:Hit)=>{go(v.asset);seek({start:v.start,end:v.end})}
  const store=async()=>{
    const rows=[...new Set(selected.map(v=>v.asset))]
    const jobs=await act<Job[]>('studio.batch',{spec:{...defaultsBatch(),action:'shots',category:'智能切分',ids:rows,
      maxShots:500,selection:selected.map(v=>({id:v.asset,start:v.start,end:v.end}))}})
    if(jobs?.length){toast('已加入 '+jobs.length+' 个镜头');task(jobs[0])}
  }
  const clear=async()=>{
    if(a&&await ask({title:'清除分析记录',description:'仅移除选定素材的镜头和字幕索引，不影响已经创建的时间线。',accept:'清除',danger:true})){
      if(await act('studio.clear',{id:a.id})){hits(undefined);select(selected.filter(v=>v.asset!==a.id));await load()}
    }
  }
  const seen=new Set<string>()
  const list:Hit[]=info?.asset===a?.id&&a&&info?info.shots.map(v=>{
    const duplicate=seen.has(v.hash)
    seen.add(v.hash)
    return {...v,asset:a.id,title:a.title,score:v.score||0,duplicate}
  }):[]
  const filtered=list.filter(v=>(!clean||!v.dark&&!v.blur)&&(!unique||!v.duplicate))
  return <div className="analyze-app collect-app">
    <div className="col">
      <Sources ids={ids} choose={choose} cards={cards} focus={a?.id} inspect={v=>{go(v.id);seek(undefined);if(tab==='智能粗剪')show('镜头')}}/>
      <div className="analyze-settings stack">
        <div className="bar"><h4>本机分析</h4><IconButton title="调整识别参数" active={advanced} onClick={()=>options(!advanced)}><SlidersHorizontal/></IconButton></div>
        {advanced?<Detection s={s} patch={p=>config({...s,...p})}/>:<small>镜头检测{s.vision?' · 语义标签':''}{s.voice?' · 语音字幕':''}</small>}
        <button className="btn primary" disabled={!a||!!progress} onClick={scan}><ScanSearch/>分析{ids.length?'已选 '+ids.length+' 项':'当前素材'}</button>
        {progress&&<button className="link" onClick={()=>task(progress)}><Spinner/>{progress.stage} {progress.progress}%</button>}
      </div>
    </div>
    <section className="col analyze-content">
      <header className="analysis-tabs bar"><div className="row small-gap">
        {['镜头','字幕','语义搜索','智能粗剪'].map(k=><button key={k} className={k===tab?'selected':''} onClick={()=>show(k)}>{k}</button>)}
      </div><small>{cards.length} 项已索引</small></header>
      <div className="scroll grow">
        {tab==='智能粗剪'?<Draft chosen={selected} query={query}/>:<>
          {a&&<div className="analysis-preview">
            <div className="analysis-screen" ref={screen}>{audition&&tab==='字幕'?
              <Player key={audition} controls playsInline autoPlay src={mediaUrl(audition)} onError={()=>{listen(undefined);toast('切点试听已失效，请重新生成',true)}}/>:
              <Preview a={a} key={a.id} region={region}/>}</div>
            <div className="stack">
              <h3 className="ellipsis" title={a.title}>{a.title}</h3>
              <small>{clock(a.duration,true)} · {info?info.category+' · '+info.shots.length+' 个镜头':'尚未分析'}</small>
              {info?.tags.length?<div className="tag-cloud">{info.tags.slice(0,5).map(k=><span key={k}>{k}</span>)}</div>:null}
              <div className="row small-gap wrap">
                {audition?<button className="btn small tinted" onClick={()=>listen(undefined)}>返回原片</button>:
                <button className="btn small" onClick={()=>batch(ids.length?ids:[a.id])}><Boxes/>批量处理</button>}
                {info&&<IconButton title="清除分析记录" onClick={clear}><Trash2/></IconButton>}
              </div>
            </div>
          </div>}
          {tab==='语义搜索'?<>
            <div className="row find-shots"><label className="m-search grow"><Search/><input placeholder="画面内容、素材名或字幕词句" value={query} aria-label="搜索镜头" onChange={e=>type(e.target.value)}
              onKeyDown={e=>{if(e.key==='Enter'&&!e.nativeEvent.isComposing)void search()}}/></label>
              <button className="btn primary" disabled={busy} onClick={search}>{busy?<Spinner/>:<Search/>}检索</button></div>
            <div className="row query-filter">
              <Tick label="排除低质" value={clean} set={v=>{filter(v);hits(undefined)}}/>
              <Tick label="去掉近似重复" value={unique} set={v=>{dedup(v);hits(undefined)}}/>
              <button className="link" aria-expanded={limit} onClick={()=>limits(!limit)}><SlidersHorizontal/>{limit?'收起条件':'更多条件'}</button>
              <small>{result?result.length+' 个候选镜头':'在本工作区查找，结果需要人工核对'}</small>
            </div>
            {limit&&<div className="shot-criteria row wrap">
              <Pick label="方向" value={direction} set={orient} options={{all:'全部',portrait:'竖屏',landscape:'横屏',square:'方形',audio:'音频'}}/>
              <NumberBox label="最短秒数" min={0} max={86400} step={.5} value={seconds} set={duration}/>
              <NumberBox label="最低质量" min={0} max={100} whole value={quality} set={minimum}/>
              <Tick label="跳过工程已用素材" value={avoidUsed} set={skip}/>
            </div>}
            {result?.length?<Hits hits={result} chosen={selected} set={select} play={play}/>:<Empty icon={<Search/>}
              title={result?'没有找到匹配的片段':'在画面和字幕里找镜头'} info="请先为素材建立画面或语音索引。留空检索可浏览全部镜头。"/>}
          </>:tab==='字幕'&&a&&!isPicture(a.file)?
            <Transcript key={a.id+a.sha} asset={a} info={info?.asset===a.id&&info.sha===a.sha?info:undefined}
              drafts={drafts.current} seek={seek} listen={listen} display={display}/>:
            tab==='字幕'?<Empty icon={<Focus/>} title="请选择一段视频或音频"/>:
            !info?<Empty icon={<Focus/>} title="先分析素材" info="选择一个或多个素材，使用左下方的分析按钮。可在参数中开启语音识别。"/>:<>
            <div className="bar query-filter"><b>镜头 · {filtered.length}</b><div className="row"><Tick label="跳过黑场和模糊" value={clean} set={filter}/>
              <Tick label="去重" value={unique} set={dedup}/></div></div>
            <Hits hits={filtered} chosen={selected} set={select} play={play}/>
          </>}
        </>}
      </div>
      {tab!=='智能粗剪'&&tab!=='字幕'&&<footer className="bar">
        <button className="link" disabled={!selected.length} onClick={()=>select([])}>已选 {selected.length} 段　清空</button>
        <div className="row"><button className="btn small" disabled={!selected.length} onClick={store}><Plus/>保存到个人库</button>
          <button className="btn small tinted" onClick={()=>show('智能粗剪')}><Sparkles/>智能粗剪</button></div>
      </footer>}
    </section>
  </div>
}
