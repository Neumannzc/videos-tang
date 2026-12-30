import {useEffect,useLayoutEffect,useMemo,useRef,useState,type PointerEvent as Hand} from 'react'
import {Captions,Clapperboard,CloudDownload,FileUp,Film,Headphones,ImagePlus,Mic,Music2,Plus,Scissors,Search,Text,Trash2,Upload,Volume2,WholeWord} from 'lucide-react'
import {call,clock,desk,Empty,IconButton,pic,running,Select,Spinner,type Asset,type Job} from '../common'
import {checkedRange,addText,textRole,defaultText,defaultsBatch,endOf,kindOf,removeRange,remapCues,trackOf,usable,type Cue,type Insight,type Item} from '../../../../packages/studio/model'
import {cutDesk} from './cut'
import {SourceSelection} from './source-range'

// The media stays in this window. WebKitGTK can skip the first pointerdown
// after a native GTK drag, especially when the next action trims an edge.
function useBinDrag(sound:boolean){
  const {dropTrack,ms,insertMedia,film}=cutDesk()
  const state=useRef<{x:number;y:number;id:number;film:string;badge?:HTMLElement;target?:HTMLElement}|null>(null)
  const clear=()=>{
    const drag=state.current
    drag?.badge?.remove()
    drag?.target?.removeAttribute('data-bin-hover')
    state.current=null
  }
  useEffect(()=>clear,[])
  const locate=(e:Hand)=>document.elementFromPoint(e.clientX,e.clientY)?.closest<HTMLElement>('.track-body,.viewbox')
  return (a:Asset)=>({
    onPointerDown(e:Hand<HTMLDivElement>){
      if(!e.isPrimary||e.button!==0||(e.target as HTMLElement).closest('button'))return
      clear()
      e.currentTarget.setPointerCapture(e.pointerId)
      state.current={id:e.pointerId,film:film.id,x:e.clientX,y:e.clientY}
    },
    onPointerMove(e:Hand){
      const drag=state.current
      if(!drag||drag.id!==e.pointerId)return
      if(!drag.badge){
        if(Math.hypot(e.clientX-drag.x,e.clientY-drag.y)<5)return
        drag.badge=document.createElement('div')
        drag.badge.className='bin-drag-badge'
        drag.badge.textContent=a.title
        document.body.append(drag.badge)
      }
      drag.badge.style.transform='translate('+(e.clientX+10)+'px,'+(e.clientY+10)+'px)'
      const target=locate(e)
      if(drag.target!==target){
        drag.target?.removeAttribute('data-bin-hover')
        drag.target=target||undefined
        target?.setAttribute('data-bin-hover','')
      }
    },
    onPointerUp(e:Hand){
      const drag=state.current
      if(!drag||drag.id!==e.pointerId)return
      const moved=drag.badge||Math.hypot(e.clientX-drag.x,e.clientY-drag.y)>=5
      clear()
      if(!moved||film.id!==drag.film)return
      const target=locate(e)
      if(target?.classList.contains('viewbox'))insertMedia(a,ms,undefined,sound)
      const track=target?.closest<HTMLElement>('[data-track]')?.dataset.track
      if(track)dropTrack.current?.(a,e.clientX,track,sound)
    },
    onPointerCancel:clear,onLostPointerCapture:clear
  })
}

function Media({audio,record}:{audio:boolean;record:()=>void}){
  const {lib,openLocal,open,project}=desk()
  const {insertMedia,ms,ranges,play}=cutDesk()
  const drag=useBinDrag(audio)
  const [range,editRange]=useState<string>()
  const [query,search]=useState(''),[filter,show]=useState('all')
  const kinds={video:'视频',audio:'音频',image:'图片',text:'字幕'}
  const group=lib.projects.find(p=>p.id===project)
  const assets=lib.assets.filter(a=>!a.trashed&&!a.missing&&(!audio||a.audio)&&
    (filter==='all'||a.kind===filter||kindOf(a)===filter||filter==='fav'&&a.favorite||filter==='project'&&group?.assets.includes(a.id))&&
    [a.title,a.topic,a.sub,a.author].join(' ').toLowerCase().includes(query.trim().toLowerCase()))
  const [peek,inspect]=useState<Asset>()
  const append=(a:Asset)=>insertMedia(a,audio&&a.width?ms:undefined,undefined,audio)
  const active=assets.find(a=>a.id===range)
  if(active)return <SourceSelection key={active.id+active.sha} a={active} append={()=>append(active)} back={()=>editRange(undefined)}/>
  return <>
    <div className="bin-actions">
      <button className="btn small" onClick={()=>openLocal()}><Upload/>导入{audio?'音频':'素材'}</button>
      {audio?<button className="btn small" onClick={record}><Mic/>录音</button>:
        <IconButton title="下载素材" onClick={()=>open('download')}><CloudDownload/></IconButton>}
      <IconButton title="打开素材库" onClick={()=>open('library')}><Film/></IconButton>
    </div>
    <div className="row small-gap bin-search">
      <label className="m-search grow"><Search/><input type="search" aria-label="筛选素材" placeholder="搜索素材" value={query} onChange={e=>search(e.target.value)}/></label>
      <Select label="筛选来源" value={filter} change={show}><option value="all">全部</option>
        {group&&<option value="project">当前项目</option>}
        <option value="raw">原片</option><option value="clip">个人</option><option value="fav">收藏</option><option value="video">视频</option>
        <option value="audio">音频</option>{!audio&&<option value="image">图片</option>}</Select>
    </div>
    {!assets.length?<Empty icon={audio?<Music2/>:<ImagePlus/>} title={audio?'暂无声音素材':'暂无匹配素材'} info="可从本机导入，或在素材库选择。"/>:
      <div className="bin-grid scroll grow">
        {assets.map(a=><div key={a.id} data-bin={a.id} title={a.title+' · 双击添加'} className={'bin-card '+(peek?.id===a.id?'pick':'')} {...drag(a)} draggable={false}
          onClick={()=>inspect(a)} onDoubleClick={e=>{if(!(e.target as HTMLElement).closest('button'))append(a)}}>
          <div className="bin-preview">{a.width?<img alt="" draggable={false} loading="lazy" src={pic(a.id)}/>:<Music2/>}
            <time>{kindOf(a)==='image'?'图片':checkedRange(a,ranges[a.id])?'选段 · '+clock(ranges[a.id]!.to-ranges[a.id]!.from):clock(a.duration)}</time>
            {kindOf(a)!=='image'&&a.duration>0&&<button className="choose-range" title="素材选段" aria-label={'选段 '+a.title}
              onClick={e=>{e.stopPropagation();inspect(a);play(false);editRange(a.id)}}><Scissors/></button>}
            <button aria-label={'添加 '+a.title} title={audio&&a.width?'仅添加原声':'添加至时间线'} onClick={e=>{e.stopPropagation();append(a)}}><Plus/></button>
          </div>
          <div className="ellipsis">{a.title}</div>
        </div>)}
      </div>}
    <div className="bin-hint ellipsis">{peek?[kinds[kindOf(peek)],peek.title].join(' · '):assets.length+' 项 · 双击添加或拖到时间线'}</div>
  </>
}
function CaptionsList(){
  const {change,film:f,pick,sel,current,insertText,row,remove,modify,target}=cutDesk()
  const {act,ask,toast}=desk()
  const [query,set]=useState(''),[sub,replace]=useState('')
  const [format,choose]=useState<'srt'|'vtt'|'ass'>('srt')
  const list=useRef<HTMLDivElement>(null)
  const [top,offset]=useState(0)
  const [height,resize]=useState(400)
  const all=useMemo(()=>f.items.filter(i=>i.kind==='text').sort((a,b)=>a.start-b.start),[f])
  const filtered=useMemo(()=>query?all.filter(i=>i.text.includes(query)):all,[all,query])
  const rowHeight=64,first=Math.max(0,Math.floor(top/rowHeight)-4)
  useLayoutEffect(()=>{
    const el=list.current!,watch=new ResizeObserver(()=>resize(el.clientHeight))
    watch.observe(el)
    return ()=>watch.disconnect()
  },[])
  useLayoutEffect(()=>{
    const el=list.current!,index=filtered.findIndex(i=>i===current)
    if(index>=0){
      if(index*rowHeight<el.scrollTop||(index+1)*rowHeight>el.scrollTop+el.clientHeight)
        el.scrollTop=Math.max(0,(index-1)*rowHeight)
    }else if(query)el.scrollTop=0
    offset(el.scrollTop)
  },[current?.id,query,target])
  const apply=(cues:Cue[])=>{
    if(!cues.length)return
    if(change(next=>{for(const cue of cues)addText(next,cue,row,current?.style)}))toast('已添加 '+cues.length+' 条字幕')
  }
  const save=async()=>{
    const cues=all.filter(i=>textRole(i)==='subtitle'&&!trackOf(f,i).hidden).map(i=>({start:i.start,end:endOf(i),text:i.text}))
    if(!cues.length)return toast('没有可导出的可见字幕。可在属性中调整文字用途。',true)
    const path=await act<string>('studio.saveSubs',{cues,format,name:f.name})
    if(path)toast('字幕已保存到 '+path)
  }
  const replaceAll=async()=>{
    if(!query)return
    const eligible=filtered.filter(i=>textRole(i)==='subtitle'&&!trackOf(f,i).locked)
    const legacy=eligible.filter(i=>!i.textRole)
    const choice=legacy.length?await ask({
      title:'替换匹配字幕',
      description:'有 '+legacy.length+' 条旧文字没有标注用途，默认跳过。'+legacy.slice(0,3).map(i=>i.text.slice(0,36)).join(' / '),
      option:'已核对，包含这些旧文字',accept:'替换'
    }):'yes'
    if(!choice)return
    const matches=new Set(eligible.filter(i=>i.textRole||choice==='checked').map(i=>i.id))
    if(!matches.size)return toast('没有符合条件的可编辑字幕。')
    if(change(next=>{
      for(const i of next.items)if(matches.has(i.id)&&i.kind==='text'&&textRole(i)==='subtitle'&&!trackOf(next,i).locked){
        i.text=i.text.replaceAll(query,()=>sub)
        if(i.text.length>6000)throw Error('替换后单条文字超过 6000 字。')
        i.name=i.text.slice(0,48)||'字幕'
      }
    })){set('');replace('');toast('已替换可编辑字幕中的匹配项')}
  }
  const ripple=async()=>{
    if(!current||current.kind!=='text'||trackOf(f,current).locked)return
    if(await ask({title:'按字幕剪掉画面',description:'将删除所有未锁定轨道中 '+clock(current.start,true)+' 至 '+clock(endOf(current),true)+' 的内容，并向前合拢。',accept:'删除并合拢',danger:true})){
      if(change(next=>removeRange(next,current.start,endOf(current))))pick()
    }
  }
  return <>
    <div className="bin-actions">
      <button className="btn small" onClick={()=>insertText()}><Plus/>加文字</button>
      <button className="btn small" onClick={async()=>{const cues=await act<Cue[]>('studio.importSubs');if(cues)apply(cues)}}><FileUp/>导入</button>
    </div>
    <div className="bin-search row small-gap">
      <input placeholder="查找" aria-label="查找字幕" className="grow" value={query} onChange={e=>set(e.target.value)}/>
      <input placeholder="替换为" aria-label="替换为" className="grow" value={sub} onChange={e=>replace(e.target.value)}/>
      <IconButton title="替换全部" disabled={!query||!filtered.length} onClick={replaceAll}><WholeWord/></IconButton>
    </div>
    <div className="grow scroll cue-list" ref={list} onScroll={e=>offset(e.currentTarget.scrollTop)}>
      <div style={{height:filtered.length*rowHeight,position:'relative'}}>
        {filtered.slice(first,first+Math.ceil(height/rowHeight)+9).map((v,n)=>
          <button key={v.id} data-cue={v.id} title={v.text} style={{position:'absolute',top:(first+n)*rowHeight,height:rowHeight}}
            className={sel.includes(v.id)?'selected':''} onClick={()=>pick(v,true)}>
            <time>{first+n+1} · {clock(v.start,true).slice(3)}</time>
            <span>{textRole(v)==='title'?'标题 · ':textRole(v)==='text'?'文字 · ':''}{v.text||'空字幕'}</span>
          </button>)}
      </div>
      {!filtered.length&&<small>{query?'没有匹配文本':'使用「识别」生成字幕，或导入 SRT、VTT、ASS。'}</small>}
    </div>
    {current?.kind==='text'&&<div className="bin-actions">
      <button className="link" onClick={ripple}>连同画面剪掉</button>
      <IconButton title="重置字幕样式" onClick={()=>modify(v=>v.style=defaultText())}><Text/></IconButton>
      <IconButton title="只删除所选片段" onClick={()=>remove()}><Trash2/></IconButton>
    </div>}
    <div className="bin-actions"><Select label="字幕格式" value={format} change={v=>choose(v as typeof format)}>
      <option value="srt">SRT</option><option value="ass">ASS</option><option value="vtt">VTT</option></Select>
      <button className="btn small" onClick={save} disabled={!all.length}>导出字幕</button></div>
  </>
}

function Recognize(){
  const {film:f,current,asset,change,tool}=cutDesk(),{lib,act,toast,analyze}=desk()
  const [ids,watch]=useState<string[]>([]),[targets,view]=useState<string[]>([])
  const [busy,wait]=useState(false)
  const playable=f.items.filter(i=>usable(i)&&asset(i.asset)?.audio&&!i.freeze)
  const jobs=lib.jobs.filter(j=>ids.includes(j.id))
  const insert=async(items:Item[])=>{
    const sources=[...new Set(items.map(i=>i.asset!))]
    const data=new Map<string,Insight>()
    for(const id of sources){
      const insight=await call<Insight>('studio.insight',{id})
      if(insight)data.set(id,insight)
    }
    const cues=items.flatMap(i=>remapCues(i,data.get(i.asset!)?.subtitles||[]))
    if(!cues.length){toast('所选范围没有识别到语音。');return}
    if(change(next=>{for(const cue of cues)addText(next,cue)})){toast('已生成 '+cues.length+' 条字幕');tool('字幕')}
  }
  useEffect(()=>{
    if(!ids.length||jobs.length!==ids.length||jobs.some(running))return
    watch([])
    if(jobs.some(j=>j.state!=='done'))return
    void insert(playable.filter(i=>targets.includes(i.id))).catch(e=>toast((e as Error).message,true))
  },[lib.jobs,ids])
  const run=async(items:Item[])=>{
    wait(true)
    try{
      const ids=[...new Set(items.map(i=>i.asset!))],missing=[]
      for(const id of ids)if(!(await call<Insight|null>('studio.insight',{id}))?.voice)missing.push(id)
      if(!missing.length){await insert(items);return}
      const adding=await act<Job[]>('studio.batch',{spec:{...defaultsBatch(),ids:missing,action:'analyze',voice:true}})
      if(adding?.length){view(items.map(i=>i.id));watch(adding.map(j=>j.id))}
    }catch(e){toast((e as Error).message,true)}finally{wait(false)}
  }
  return <div className="stack scroll recognize">
    <Captions/><h3>本地语音字幕</h3>
    <small>支持中文、粤语、英语、日语、韩语。识别只在本机运行，已分析的素材可直接复用。</small>
    <button className="btn primary" onClick={()=>current&&run([current])} disabled={!current||!playable.includes(current)||!!ids.length||busy}>
      <Volume2/>识别当前片段</button>
    <button className="btn" onClick={()=>run(playable.filter(i=>!i.silent&&!trackOf(f,i).muted))} disabled={!playable.some(i=>!i.silent&&!trackOf(f,i).muted)||!!ids.length||busy}>
      识别有声片段</button>
    {(busy||!!ids.length)&&<div className="row"><Spinner/><small>{jobs.find(running)?.stage||'正在读取语音'}</small></div>}
    <small>完成后将在时间线上插入可编辑字幕。关闭面板后仍可在智能分析中查看识别结果。</small>
    <button className="link" onClick={()=>analyze(current?.asset)}>查看分析记录</button>
  </div>
}

export function Bin({record}:{record:()=>void}){
  const {source,tool}=cutDesk()
  const tabs=[['素材',Clapperboard],['声音',Headphones],['字幕',Text],['识别',Captions]] as const
  return <aside className="media-bin col">
    <header className="bin-tabs">{tabs.map(([name,Icon])=><button key={name} className={source===name?'pick':''} onClick={()=>tool(name)}><Icon/>{name}</button>)}</header>
    {source==='字幕'?<CaptionsList/>:source==='识别'?<Recognize/>:<Media key={source} audio={source==='声音'} record={record}/>}
  </aside>
}
