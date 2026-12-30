import {isPicture} from '../../../packages/studio/model'
import {useEffect,useRef,useState} from 'react'
import {Check,Clapperboard,Columns3,Expand,
  FolderOpen,Keyboard,MonitorPlay,Pause,Play,RefreshCcw,RotateCcw,Save,
  Scissors,SquareDashed,StepBack,StepForward,Volume2,VolumeX,WandSparkles} from 'lucide-react'
import {call,Choice,clamp,clock,desk,type QuickCut,Empty,IconButton,Player,mediaUrl,ProjectPicker,Select,running,Spinner,usePreviousJob,
 type Asset,type Job,type Mode,type Rect,type EditRequest} from './common'
import {Timeline} from './timeline'
import {usePreview} from './preview'
import {BoxPanel,Compare,Overlay} from './clean'
import {modeName} from './library'

function nameFor(all:Asset[],a:Asset,clip?:Asset,topic?:string,sub?:string){
  const stem=Array.from((clip||a).title).slice(0,38).join('').replace(/[\\/:*?"<>|]/g,'_').replace(/^\.+/,'').trim()
  const prefix=stem+(clip?' · 重剪':' · 片段')
  let n=1
  while(all.some(v=>!v.trashed&&v.kind==='clip'&&v.title===prefix+' '+n&&v.topic===topic&&(v.sub||'')===(sub||'')))n++
  return prefix+' '+n
}
export function Editor({selected,review}:{selected?:string;review?:Job}){
  const {lib,view,openLocal,project}=desk()
  const active=lib.projects.find(p=>p.id===project)
  const candidates=lib.assets.filter(a=>a.kind==='raw'&&a.width>0&&!isPicture(a.file)&&!a.trashed&&!a.missing)
  const from=selected?lib.assets.find(a=>a.id===selected):candidates.find(a=>!active||active.assets.includes(a.id))||candidates[0]
  const file=from&&candidates.find(v=>v.id===(from.clip?.source||from.id))
  const [id,keep]=useState(file?.id)
  useEffect(()=>{if(file&&!id)keep(file.id)},[file?.id])
  const current=candidates.find(a=>a.id===id)
  if(!current||selected&&(!from||from.clip&&from.clip.sourceHash!==current.sha)){
    return <div className="editor-empty"><Empty icon={<Clapperboard/>} title={selected?'原片暂不可用':'选择一段视频开始剪辑'} info="从素材库选择原片，或打开本地视频。导入后可以随时回到原片重剪。">
      <div className="row wrap"><button className="btn primary" onClick={()=>openLocal(true)}><FolderOpen/>打开本地视频</button>
      <button className="btn" onClick={()=>view(undefined,'raw')}>从素材库选择</button></div>
    </Empty></div>
  }
  return <Cutter key={current.id} list={candidates} file={current} clip={from?.clip?from:undefined} prior={review}/>
}
function Cutter({list,file,clip,prior}:{list:Asset[];file:Asset;clip?:Asset;prior?:Job}){
  const {lib,project,data,act,toast,view,edit,task,openLocal,app}=desk()
  const ref=useRef<HTMLVideoElement>(null)
  const screen=useRef<HTMLDivElement>(null)
  const [shape,size]=useState({width:0,height:0})
  const [playing,setPlaying]=useState(false)
  const [ready,setReady]=useState(false)
  const [muted,mute]=useState(false)
  const [bad,fail]=useState(false)
  const [full,setFull]=useState(false)
  const draft=prior?.resume
  const initialStart=draft?.start??clip?.clip?.start??0,initialEnd=draft?.end??clip?.clip?.end??Math.min(file.duration,5000)
  const [start,setStart]=useState(initialStart)
  const [end,setEnd]=useState(initialEnd)
  const [at,setAt]=useState(initialStart)
  const previewing=useRef(false)
  const [selectedOnly,setOnly]=useState(false)
  const [boxes,setBoxes]=useState<Rect[]>(draft?.boxes||clip?.clip?.boxes||[])
  const [selected,select]=useState(0)
  const [mode,setMode]=useState<Mode>(draft?.mode||clip?.clip?.mode||'original')
  const [quick,enableQuick]=useState(false)
  const [check,eligible]=useState<QuickCut>()
  const canCopy=mode==='original'&&!boxes.length
  useEffect(()=>{
    eligible(undefined)
    if(!quick||!canCopy||app!=='editor')return
    let current=true
    const timer=setTimeout(()=>{
      void call<QuickCut>('clip.check',{source:file.id,sha:file.sha,start,end,mode:'original'})
        .then(value=>{if(current)eligible(value)})
        .catch(()=>{if(current)eligible({start,end,eligible:false,reason:'无法预检，保存时重新核对'})})
    },210)
    return ()=>{clearTimeout(timer);current=false}
  },[quick,canCopy,app,file.sha,file.id,start,end])
  const [cleaning,setCleaning]=useState(!!boxes.length)
  const [category,cat]=useState(draft?.category||clip?.topic||data.prefs.category||'我的片段')
  const [sub,subcat]=useState(draft?.sub??clip?.sub??data.prefs.sub??'')
  const [title,name]=useState(()=>draft?.title||nameFor(lib.assets,file,clip,category,sub))
  const [comparison,compareId]=useState<string|undefined>(prior?.id)
  const [show,compare]=useState(false)
  const [exportId,saveId]=useState<string>()
  const [proxyId,convert]=useState<string>()
  const [processing,wait]=useState(false)
  const [guides,guide]=useState(false)
  const [loop,repeat]=useState(false)
  const [speed,rate]=useState(1)
  const proxy=usePreviousJob(proxyId)
  const review=usePreviousJob(comparison)
  const saved=usePreviousJob(exportId)
  const result=lib.assets.find(a=>a.id===saved?.asset&&!a.trashed)
  const progress=[review,saved,proxy].find(j=>j&&running(j))
  const loaded=proxy?.state==='done'
  const span=file.duration
  const step=1000/(file.fps||25)
  const busy=!!progress||processing
  const topics=[...new Set(lib.assets.filter(a=>a.kind==='clip').map(a=>a.topic))]
  const subs=[...new Set(lib.assets.filter(a=>a.kind==='clip'&&a.topic===category).map(a=>a.sub).filter(Boolean))]
  const limits=()=>({start,end,boxes})
  const signature=JSON.stringify(limits())
  const last=useRef(draft?signature:'')
  const transport=usePreview(()=>{
    setPlaying(false)
    toast('无法播放该视频，可尝试兼容预览。',true)
  })
  const ms=()=>Math.round((ref.current?(transport.cue(ref.current)?.time??ref.current.currentTime):0)*1000)
  const pause=()=>{
    if(ref.current)transport.pause(ref.current)
    setPlaying(false);previewing.current=false;setOnly(false)
  }
  const seek=(t:number)=>{
    const v=clamp(Math.round(t),0,span)
    pause();setAt(v)
    if(ref.current&&ready)ref.current.currentTime=v/1000
  }
  const play=(only=false)=>{
    const v=ref.current
    if(!v||!ready)return
    previewing.current=only;setOnly(only)
    transport.start(v,only?start/1000:ms()>=span-2?0:v.currentTime)
    setPlaying(true)
  }
  const toggle=()=>playing?pause():void play()
  const pick=(a:number,b:number,jump:number)=>{
    if(a<0||b>span||a>=b)return toast('入点应早于出点，且两者都在原片范围内。',true)
    setStart(Math.round(a));setEnd(Math.round(b));seek(jump)
  }
  const mark=(enter:boolean)=>{
    const t=ms()
    if(enter){const a=clamp(t,0,span-1);pick(a,a>=end?Math.min(span,a+5000):end,a)}
    else{const b=clamp(t,1,span);pick(b<=start?Math.max(0,b-5000):start,b,b)}
  }
  const reset=()=>{
    pick(0,Math.min(5000,span),0)
    setMode('original');setBoxes([]);select(0);setCleaning(false)
  }
  const boxInput={file,boxes,index:selected,select,set:(next:Rect[])=>{
    setBoxes(next)
    if(!next.length)setMode('original')
    else if(!boxes.length)setMode('repair')
  }}
  const submit=async(preview:boolean)=>{
    if(busy||!ready)return
    if(preview&&review?.ready&&last.current===signature){pause();compare(true);return}
    if(!preview&&(!category.trim()||!title.trim()))return toast('请填写片段名称和一级分类。',true)
    if((preview||mode!=='original')&&!boxes.length){setCleaning(true);toast('请先在画面上框选清理区域。',true);return}
    pause();wait(true)
    const request:EditRequest={source:file.id,start,end,title,mode,boxes,category,sub,project,
      quickCut:quick&&canCopy&&!preview,
      review:!preview&&review?.ready&&last.current===signature?review.id:undefined}
    const j=await act<Job>('edit',{compare:preview,edit:request})
    if(j){
      if(preview){compareId(j.id);last.current=signature}
      else{
        saveId(j.id)
        void act('prefs',{category,sub})
      }
    }
    wait(false)
  }
  const removeReview=(id:string)=>void act('discard',{id})
  useEffect(()=>{
    if(review?.ready){
      if(signature===last.current)compare(true)
      else{removeReview(review.id);compareId(undefined);compare(false)}
    }
  },[review?.ready,signature])
  useEffect(()=>{
    if(!result||saved?.state!=='done')return
    name(nameFor(lib.assets,file,clip,category,sub));compareId(undefined);compare(false)
  },[result?.id])
  useEffect(()=>{
    const el=screen.current
    if(!el)return
    const observer=new ResizeObserver(([entry])=>{
      const r=entry.contentRect
      const k=Math.min(r.width/file.width,r.height/file.height)
      size({width:file.width*k,height:file.height*k})
    })
    observer.observe(el);return ()=>observer.disconnect()
  },[file.width,file.height])
  useEffect(()=>{
    if(loaded){fail(false);setReady(false)}
  },[loaded])
  useEffect(()=>{
    if(ref.current)transport.speed(ref.current,speed)
  },[speed,ready])
  useEffect(()=>{
    if(!playing)return
    let frame=0,last=-1
    const tick=()=>{
      const t=ms()
      if(previewing.current&&t>=end-2){
        if(loop&&ref.current){ref.current.currentTime=start/1000;void ref.current.play()}
        else{seek(end);return}
      }else if(t-last>=Math.max(16,step-2)||t<last||last<0){last=t;setAt(t)}
      frame=requestAnimationFrame(tick)
    }
    frame=requestAnimationFrame(tick)
    return ()=>cancelAnimationFrame(frame)
  },[playing,start,end,loop])
  useEffect(()=>{
    if(app!=='editor')pause()
  },[app])
  useEffect(()=>{
    if(app!=='editor'||show)return
    const key=(e:KeyboardEvent)=>{
      if(e.isComposing||document.querySelector('.desktop>.shade')||e.target instanceof Element&&e.target.closest('input,textarea,select'))return
      const k=e.key.toLowerCase()
      const actions:Record<string,()=>void>={
        i:()=>mark(true),o:()=>mark(false),p:()=>void play(true),' ':toggle,m:()=>mute(!muted),f:()=>setFull(!full),
        arrowleft:()=>seek(ms()-(e.shiftKey?5000:step)),arrowright:()=>seek(ms()+(e.shiftKey?5000:step)),
        '?':()=>guide(!guides),escape:()=>{guide(false);setFull(false)}
      }
      const fn=e.ctrlKey||e.metaKey?k==='s'?()=>submit(false):undefined:actions[k]
      if(fn){e.preventDefault();fn()}
    }
    window.addEventListener('keydown',key)
    return ()=>window.removeEventListener('keydown',key)
  })
  const proxyVideo=async()=>{
    const j=await act<Job>('proxy',{id:file.id})
    if(j)convert(j.id)
  }
  return <div className={'cutter col '+(full?'cinema':'')}>
    <header className="editor-top row">
      <button className="btn small flat" onClick={()=>openLocal(true)}><FolderOpen/>打开本地</button>
      <span className="vline"/>
      <Select value={file.id} label="选择原片" css="source-select" change={id=>{const a=list.find(x=>x.id===id);if(a)edit(a)}}>
        {list.map(a=><option key={a.id} value={a.id}>{a.title}{a.page&&a.page>1?' · P'+a.page:''}</option>)}
      </Select>
      {clip&&<small className="re-cut">重剪</small>}
      <small className="source-meta">{file.width} × {file.height}　{+(file.fps||0).toFixed(2)} fps</small>
      <div className="spacer"/>
      <ProjectPicker/>
      <IconButton title="快捷键帮助" onClick={()=>guide(!guides)}><Keyboard/></IconButton>
      <IconButton title="重置选段与清理框" onClick={reset}><RotateCcw/></IconButton>
    </header>
    <section className="editor-body grow">
      <div className="preview-pane col grow">
        <div className="editor-screen grow" ref={screen}>
          {!bad?<div className="player" style={shape}>
            <Player key={file.id+String(loaded)} ref={ref} src={mediaUrl(file.id,loaded)} preload="metadata" muted={muted} playsInline
              onClick={toggle} onDoubleClick={()=>setFull(!full)}
              onLoadedMetadata={e=>{setReady(true);if(!transport.cue(e.currentTarget)&&at>0)e.currentTarget.currentTime=at/1000}}
              onCanPlay={e=>transport.ready(e.currentTarget)}
              onError={()=>{fail(true);setReady(false);setPlaying(false)}} onPlay={()=>setPlaying(true)}
              onPause={e=>{if(e.currentTarget.paused&&!transport.cue(e.currentTarget))setPlaying(false)}}
              onSeeked={e=>{transport.ready(e.currentTarget);setAt(ms())}} onEnded={()=>{
                if(previewing.current&&loop)void play(true)
                else{pause();setAt(span)}
              }}/>
            {cleaning&&!full&&<Overlay {...boxInput}/>}
          </div>:<Empty title="需要兼容预览" icon={<MonitorPlay/>} info={proxy?.message||'可将视频转换成临时预览，仍从原片导出。'}>
            <button className="btn primary" disabled={busy} onClick={proxyVideo}>{busy?<Spinner/>:null}生成兼容预览</button>
          </Empty>}
          {cleaning&&!full&&<span className="drawing-tip">拖动框选 · {boxes.length} / 6</span>}
          {loaded&&<span className="proxy-label">兼容预览</span>}
        </div>
        <div className="transport row">
          <div className="position mono">{clock(at,true)} <small>/ {clock(span)}</small></div>
          <div className="play-buttons row small-gap">
            <IconButton title="前一帧（←）" disabled={!ready} onClick={()=>seek(ms()-step)}><StepBack/></IconButton>
            <IconButton title={playing?'暂停（空格）':'播放（空格）'} css="main-play" disabled={!ready} onClick={toggle}>{playing?<Pause fill="currentColor"/>:<Play fill="currentColor"/>}</IconButton>
            <IconButton title="后一帧（→）" disabled={!ready} onClick={()=>seek(ms()+step)}><StepForward/></IconButton>
          </div>
          <div className="row small-gap">
            <Select label="播放速度" value={String(speed)} change={v=>rate(Number(v))}>{[.25,.5,.75,1,1.25,1.5,2].map(n=><option key={n} value={n}>{n}×</option>)}</Select>
            <IconButton title="静音（M）" active={muted} disabled={!file.audio} onClick={()=>mute(!muted)}>{muted||!file.audio?<VolumeX/>:<Volume2/>}</IconButton>
            <IconButton title="放大预览（F）" onClick={()=>setFull(!full)}><Expand/></IconButton>
          </div>
        </div>
      </div>
      <aside className="edit-inspector col">
        <div className="inspector-scroll scroll grow">
          <div className="edit-block">
            <h3><Scissors/>截取片段</h3>
            <div className="row small-gap mark-buttons">
              <button className="btn grow" disabled={!ready} onClick={()=>mark(true)}>设为入点 <kbd>I</kbd></button>
              <button className="btn grow" disabled={!ready} onClick={()=>mark(false)}>设为出点 <kbd>O</kbd></button>
            </div>
            <div className="row small-gap">
              <button className="btn grow" disabled={!ready} onClick={()=>selectedOnly&&playing?pause():play(true)}>{selectedOnly&&playing?<Pause/>:<Play/>}预览选段 <kbd>P</kbd></button>
              <IconButton title="循环选段" active={loop} onClick={()=>repeat(!loop)}><RefreshCcw/></IconButton>
            </div>
          </div>
          <div className="edit-block">
            <div className="bar"><h3><WandSparkles/>画面清理</h3>
              <button className={'btn small '+(cleaning?'tinted':'')} onClick={()=>{pause();setCleaning(!cleaning)}}><SquareDashed/>{cleaning?'结束框选':'框选区域'}</button>
            </div>
            {cleaning&&<BoxPanel {...boxInput}/>}
            {boxes.length?<><Choice value={mode} label="处理方式" items={[['original','原始画面'],['repair','局部修复'],['crop','裁剪画面']]} change={s=>setMode(s as Mode)}/>
              <button className="btn tinted" disabled={busy||!ready} onClick={()=>submit(true)}><Columns3/>{review?.ready?'查看对比结果':'生成三版对比'}</button>
              {review?.ready&&<p>已选择{modeName[mode]}，保存时使用预览版本。</p>}</>:<p>可在原片上框选最多 6 处，比较修复和裁剪效果。</p>}
          </div>
          <div className="edit-block">
            <h3><Clapperboard/>保存到个人素材库</h3>
            <label className="tick row small-gap"><input type="checkbox" aria-label="优先无损快剪" checked={quick&&canCopy} disabled={!canCopy||busy}
              onChange={e=>enableQuick(e.target.checked)}/>优先无损快剪</label>
            {quick&&canCopy&&<div className="quick-check">
              <b>实际入点 {clock(start,true)}</b>
              {!check||check.start!==start||check.end!==end?<p>正在检查原片关键帧…</p>:check.eligible?
                <p>可尝试直接复制 {check.frames} 帧。核验不通过时按原选区编码。</p>:
                <><p>{check.reason}，将按原选区编码。</p>
                  {check.previousKey!==undefined&&check.previousKey<start&&<button className="link" disabled={busy}
                    onClick={()=>pick(check.previousKey!,end,check.previousKey!)}>改用前一入点 {clock(check.previousKey,true)}</button>}
                  {check.previousEndKey!==undefined&&check.previousEndKey>start&&check.previousEndKey<end&&<button className="link" disabled={busy}
                    onClick={()=>pick(start,check.previousEndKey!,check.previousEndKey!)}>改用前一出点 {clock(check.previousEndKey,true)}</button>}
                </>}
              {file.audio&&<small>复制时按 AAC 音频包截取，片尾可能短约 24 毫秒。需逐样本处理时请关闭。</small>}
            </div>}
            <label className="field">片段名称<input aria-label="片段名称" value={title} placeholder="填写片段名称" onChange={e=>name(e.target.value)}/></label>
            <div className="row small-gap">
              <label className="field grow">一级分类<input aria-label="一级分类" list="topics" placeholder="我的片段" value={category} onChange={e=>cat(e.target.value)}/></label>
              <label className="field grow">二级分类<input aria-label="二级分类" list="subs" placeholder="可选" value={sub} onChange={e=>subcat(e.target.value)}/></label>
            </div>
            <datalist id="topics">{topics.map(t=><option key={t} value={t}/>)}</datalist>
            <datalist id="subs">{subs.map(t=><option key={t} value={t}/>)}</datalist>
          </div>
        </div>
        <div className="save-panel">
          {progress?<><div className="bar"><button className="link" onClick={()=>task(progress)}>{progress.stage} · {progress.progress}%</button>
            <button className="link" onClick={()=>act('jobs.cancel',{id:progress.id})}>取消</button></div><progress value={progress.progress} max={100}/></>:
          <>{result&&saved?.quickCut&&<small className="quick-result">{saved.message}{saved.quickCut.copied&&!!saved.quickCut.audioTailMs?' · 原声尾差 '+saved.quickCut.audioTailMs+' ms':''}</small>}
            {result&&<button className="link saved-link" onClick={()=>view(result)}><Check/>已保存 · 查看片段</button>}
            <button className="btn primary" disabled={!ready||busy} onClick={()=>submit(false)}><Save/>保存片段 <kbd>Ctrl S</kbd></button></>}
        </div>
      </aside>
    </section>
    <Timeline file={file} at={at} start={start} end={end} seek={seek} select={pick}/>
    {show&&review?.ready&&<Compare job={review} selected={mode} close={()=>compare(false)} choose={v=>{setMode(v);compare(false);setCleaning(false)}}/>}
    {guides&&<div className="shade" onClick={()=>guide(false)}><div className="modal">
      <h2>剪辑快捷键</h2>
      {[['播放 / 暂停','空格'],['后退 / 前进一帧','←　→'],['后退 / 前进 5 秒','Shift + ← / →'],['设置入点 / 出点','I　O'],['预览选段','P'],['静音 / 放大预览','M　F'],['保存片段','Ctrl + S']].map(([label,key])=><div className="bar" key={label}>{label}<kbd>{key}</kbd></div>)}
      <p>点击时间轴定位，拖动两端调节选段，拖动中间整体平移。长视频可用下方滑杆移动时间窗口。</p>
      <button className="btn primary">知道了</button>
    </div></div>}
  </div>
}
