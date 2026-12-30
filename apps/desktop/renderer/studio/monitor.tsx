import {useEffect,useLayoutEffect,useMemo,useRef,useState} from 'react'
import {ChevronsLeft,ChevronsRight,Expand,Maximize,Minimize2,Pause,Play,SkipBack,Volume2,VolumeX} from 'lucide-react'
import {api,call,desk,IconButton,mediaUrl,pic,Player,releaseVideo,type Job} from '../common'
import {drawFrame,layers,PaintKit,visualRows,type Surface} from '../../../../packages/studio/composite'
import {atFrame,formatTime,frameMS,limit,rateAt,sourceTime,total,type Film,type Item} from '../../../../packages/studio/model'
import {HoverFrame} from './hover'
import {useCanvasEdit} from './canvas-edit'
import type {Painted} from '../../../../packages/studio/regions'
import {cutDesk} from './cut'
import {PreviewPanel,type Band} from './previews'
import {monitorAudio} from '../monitor-audio'

const timeKey=(ms:number)=>Math.round(ms/100)*100
const make=(width:number,height:number)=>Object.assign(document.createElement('canvas'),{width,height})
type Stream={el:HTMLVideoElement|HTMLImageElement;last:number;recoverAt?:number;compat?:HTMLImageElement}
function free(v:Stream){
  if(v.el instanceof HTMLVideoElement){v.el.onseeked=v.el.onloadeddata=v.el.onerror=null;releaseVideo(v.el)}
  else {v.el.onload=v.el.onerror=null;v.el.removeAttribute('src')}
  if(v.compat){v.compat.onload=null;v.compat.removeAttribute('src')}
}
function useSound(f:Film,playing:boolean,ms:number,muted:boolean){
  const {time,play}=cutDesk()
  const {toast}=desk()
  const level=useRef<HTMLDivElement>(null)
  const waitingForAudio=useRef(false)
  const audio=useRef<AudioContext|undefined>(undefined)
  useEffect(()=>()=>{void audio.current?.close()},[])
  useEffect(()=>{
    waitingForAudio.current=false
    if(!playing){if(level.current)level.current.style.width='0';return}
    let closed=false,id=0,from=ms
    const length=total(f)
    const hasAudio=!muted&&f.items.some(i=>['audio','video'].includes(i.kind)&&!i.silent&&!i.freeze&&!f.tracks.find(t=>t.id===i.track)?.muted)
    let last=-1
    const advance=(t:number)=>{
      const index=Math.floor(t*Math.min(f.fps,60)/1000)
      if(index!==last){last=index;time(Math.max(ms,Math.round(t)))}
    }
    if(!hasAudio){
      const origin=performance.now()
      if(level.current)level.current.style.width='0'
      const tick=()=>{
        const now=ms+performance.now()-origin
        if(now>=length){time(length);play(false);return}
        advance(now)
        id=requestAnimationFrame(tick)
      }
      id=requestAnimationFrame(tick)
      return ()=>cancelAnimationFrame(id)
    }
    // Let video decoders seek, but don't run past the still while the
    // initial mix is loading and the timeline clock is stopped.
    waitingForAudio.current=true
    if(api.nativePreview){
      return monitorAudio(f,ms,length,1,()=>1,(at,peak)=>{
        if(at>ms)waitingForAudio.current=false
        if(level.current)level.current.style.width=limit(peak*100,0,100)+'%'
        if(at>=length){time(length);play(false)}
        else advance(at)
      },message=>{
        waitingForAudio.current=false
        play(false)
        toast('声音预览失败。'+message,true)
      })
    }
    const nodes=new Set<AudioBufferSourceNode>()
    const ctx=audio.current??=new AudioContext({sampleRate:48000})
    const analyser=ctx.createAnalyser()
    analyser.fftSize=512
    analyser.connect(ctx.destination)
    const data=new Uint8Array(512)
    let origin=0,buffered=ms,loading=false,failed=false,peak=0
    const tick=()=>{
      if(closed)return
      let now=ms+(ctx.currentTime-origin)*1000
      if(!failed&&hasAudio&&buffered<length){
        if(now>buffered){origin=ctx.currentTime-(buffered-ms)/1000;now=buffered}
        if(buffered-now<1500&&!loading)void fill()
      }
      if(now>=length){time(length);play(false);return}
      advance(now)
      if(level.current){
        analyser.getByteTimeDomainData(data)
        let peak=0
        for(let k=0;k<data.length;k++)peak=Math.max(peak,Math.abs(data[k]-128))
        level.current.style.width=limit(peak*2,0,100)+'%'
      }
      id=requestAnimationFrame(tick)
    }
    const fill=async()=>{
      loading=true
      const start=from,end=Math.min(length,start+(from===ms?1600:3200))
      try{
        const block=await call<{samples:Float32Array;peak:number}>('studio.sound',{film:f,start,end,peak})
        const samples=block.samples
        peak=block.peak
        if(closed)return
        if(from===ms||ctx.currentTime>origin+(start-ms)/1000)origin=ctx.currentTime+.03-(start-ms)/1000
        const buffer=ctx.createBuffer(2,samples.length/2,48000)
        for(let c=0;c<2;c++){
          const channel=buffer.getChannelData(c)
          for(let j=0;j<channel.length;j++)channel[j]=samples[2*j+c]
        }
        const node=ctx.createBufferSource()
        node.buffer=buffer;node.connect(analyser)
        nodes.add(node);node.onended=()=>{nodes.delete(node);node.disconnect()}
        node.start(origin+(start-ms)/1000)
        buffered=from=end
      }catch(e){if(!closed){failed=true;toast('声音预览失败。'+(e as Error).message,true)}}
      finally{loading=false}
    }
    void (async()=>{
      try{
        await ctx.resume()
        if(closed)return
        if(hasAudio)await fill()
        if(closed)return
        if(!origin)origin=ctx.currentTime
        waitingForAudio.current=false
        id=requestAnimationFrame(tick)
      }catch(e){if(!closed){toast((e as Error).message,true);play(false)}}
    })()
    return ()=>{
      closed=true;cancelAnimationFrame(id)
      for(const n of nodes){n.stop();n.disconnect()}
      analyser.disconnect()
      if(ctx.state==='running')void ctx.suspend().catch(()=>{})
    }
  },[playing,f,muted])
  return {level,waitingForAudio}
}

export function Monitor(){
  const {film:f,ms,play,playing,seek,length,asset,view,setView,time,typeset,narrating,prepareVoice,take}=cutDesk()
  const {toast,app,lib}=desk()
  const wrap=useRef<HTMLDivElement>(null)
  const progress=useRef<HTMLInputElement>(null),stamp=useRef<HTMLElement>(null)
  const shown=narrating?take.current.at??ms:ms
  const streams=useRef(new Map<string,Stream>())
  const kit=useMemo(()=>new PaintKit(make),[])
  const rows=useMemo(()=>visualRows(f),[f])
  const [muted,mute]=useState(false)
  const [resolution,quality]=useState(960)
  const [compat,warning]=useState(false)
  const [exact,setExact]=useState(false)
  const nativeFrame=useRef(false)
  const [segment,setSegment]=useState<{at:number;id?:string;rest?:Band[]}>()
  const serial=useRef(0)
  const stopSegment=()=>{
    ++serial.current
    if(segment&&!segment.id)void call('studio.monitor',{stop:true}).catch(()=>{})
    setSegment(undefined)
  }
  const replay=([first,...rest]:Band[])=>{
    if(!first)return
    stopSegment()
    play(false)
    setSegment({at:first.start,id:first.id,rest})
  }
  const previewSegment=async()=>{
    if(segment){stopSegment();return}
    play(false)
    const ticket=++serial.current,at=ms>=length?0:ms
    setSegment({at})
    try{
      const clip=await call<{id:string}>('studio.monitor',{film:f,at,resolution,length:10000})
      if(ticket===serial.current)setSegment({at,id:clip.id})
    }catch(err){
      if(ticket===serial.current){setSegment(undefined);toast('分段预览失败。'+(err as Error).message,true)}
    }
  }
  useEffect(()=>{if(segment)stopSegment()},[f,ms,app,resolution])
  useEffect(()=>{if(playing&&segment)stopSegment()},[playing])
  const {level:meter,waitingForAudio}=useSound(f,playing&&!narrating,ms,muted)
  const ratio=Math.min(1,resolution/Math.max(f.width,f.height))
  const w=Math.round(f.width*ratio),h=Math.round(f.height*ratio)
  const redraw=useRef<()=>void>(()=>{})
  const px=ms===length?Math.max(0,ms-1):ms
  const {display,box,drag,screen,painted,draft}=useCanvasEdit(px,redraw,!!segment)
  const [proxyJobs,remember]=useState<Record<string,string>>({})
  const [broken,skip]=useState<string[]>([])
  const requested=useRef(new Set<string>())
  const [proxy,setProxy]=useState(()=>{
    try{return localStorage.getItem('tang.studio.proxy')!=='off'}catch{return true}
  })
  const choose=(value:boolean)=>{
    setProxy(value)
    try{localStorage.setItem('tang.studio.proxy',value?'on':'off')}catch{}
    requested.current.clear()
    remember({})
    skip([])
  }
  const large=proxy&&resolution===480&&app==='studio'?[...new Set(layers(rows,px).flatMap(({item:i})=>{
    const a=i.asset&&asset(i.asset)
    return a&&i.kind==='video'&&Math.max(a.width,a.height)>960?[a.id]:[]
  }))].join(','):''
  useEffect(()=>{
    if(!large)return
    const timer=window.setTimeout(()=>{
      for(const id of large.split(',')){
        if(requested.current.has(id))continue
        requested.current.add(id)
        void call<Job>('proxy',{id}).then(j=>remember(old=>({...old,[id]:j.id}))).catch(()=>skip(old=>[...old,id]))
      }
    },300)
    return ()=>clearTimeout(timer)
  },[large])
  const jobs=large?large.split(',').map(id=>lib.jobs.find(j=>j.id===proxyJobs[id])):[]
  const ready=jobs.flatMap(j=>j?.state==='done'&&j.asset&&j.proxyAligned&&j.proxySource===asset(j.asset)?.sha&&!broken.includes(j.asset)?[j.asset]:[])
  const frameTime=1000*Math.max(0,Math.min(Math.floor((px+.500001)*f.fps/1000),Math.ceil(length*f.fps/1000-1e-7)-1))/f.fps
  const quick=!playing&&ready.length>0&&layers(rows,frameTime).every(({item:i})=>
    i.kind!=='video'||!!i.asset&&ready.includes(i.asset)&&!i.reverse&&!i.freeze)
  const proxyKey=ready.join(',')
  const keyFor=(i:Item)=>i.id+':'+i.asset+(i.asset&&ready.includes(i.asset)?':proxy':'')
  function source(i:Item,dt:number,preview=false):Surface|undefined{
    if(!i.asset)return
    const a=asset(i.asset)
    if(!a||a.missing||a.trashed||i.sha!==a.sha)return
    const key=keyFor(i)
    let ref=streams.current.get(key)
    if(!ref){
      const onload=()=>redraw.current()
      const el=i.kind==='image'?new Image():document.createElement('video')
      ref={el,last:-1};streams.current.set(key,ref)
      if(el instanceof HTMLVideoElement){
        el.playsInline=true;el.preload='auto';el.muted=true
        el.onloadeddata=onload;el.onseeked=onload
      }else el.onload=onload
      el.onerror=()=>{
        if(streams.current.get(key)!==ref)return
        if(ready.includes(i.asset!)){skip(old=>[...old,i.asset!]);return}
        warning(true)
        ref!.compat=new Image();ref!.compat.onload=onload;ref!.last=-1;onload()
      }
      el.src=mediaUrl(i.asset,ready.includes(i.asset),i.kind==='image')
    }
    // Only the running decoder needs a lead. Title changes, cuts and keyframes
    // must stay on the captured sample's timeline.
    const forward=playing&&!i.freeze&&!i.reverse&&rateAt(i,dt)>=.25&&dt<i.length-1
    const decodeAt=narrating&&forward&&!ref.compat?Math.min(i.length-1,dt+(take.current.lead??0)):dt
    const target=limit(sourceTime(i,decodeAt)-(i.reverse?.01:0),0,Math.max(0,a.duration-.5))
    if(ref.compat){
      const at=i.kind==='image'?0:timeKey(target)
      if(ref.last!==at){ref.last=at;ref.compat.src=pic(i.asset,at)}
      const img=ref.compat
      if(img.complete&&img.naturalWidth)return {image:img,width:img.naturalWidth,height:img.naturalHeight}
      return
    }
    const el=ref.el
    if(el instanceof HTMLImageElement){
      if(el.complete&&el.naturalWidth)return {image:el,width:el.naturalWidth,height:el.naturalHeight}
      return
    }
    if(!el.readyState)return
    // Seek inside a confirmed constant-rate sample, away from the boundary
    // where a decoder may still expose the previous frame.
    const v=preview?(Math.floor(target*a.fps/1000+1e-7)+.35)/a.fps:target/1000
    const drift=v-el.currentTime,now=performance.now()
    // A delayed seeked event must not start another seek before playback has
    // presented a frame. WebKit can otherwise stay in a seek loop when busy.
    const resync=!forward||(el.paused&&Math.abs(drift)>.04)||(Math.abs(drift)>.075&&now>=(ref.recoverAt??0))
    if(resync&&Math.abs(drift)>.00045&&!(playing&&el.seeking)){
      el.currentTime=Math.min(isFinite(el.duration)?Math.max(0,el.duration-.0001):v,v)
      if(forward)ref.recoverAt=now+500
    }
    if(forward){
      const speed=rateAt(i,dt)
      if(Math.abs(el.playbackRate-speed)>.001)el.playbackRate=speed
      if(!waitingForAudio.current&&el.paused&&!el.ended)void el.play().catch(()=>{})
    }else if(!el.paused)el.pause()
    // WebKit may still expose frame zero while seeking on play/resume.
    // Keep the last composite until the forward decoder reaches the seek.
    if((forward||narrating)&&el.seeking)return
    if(preview&&(el.seeking||Math.abs(el.currentTime-v)>.003))return
    if(el.videoWidth&&el.readyState>=2)return {image:el,width:el.videoWidth,height:el.videoHeight}
  }
  useEffect(()=>{
    // Never start a take with a stale frame or the decoder's frame zero.
    // The precise still stays on the monitor while playback streams seek.
    prepareVoice.current=async cancelled=>{
      if(segment)throw Error('请先退出合成预览。')
      const list=layers(rows,frameTime)
      const start=performance.now()
      while(!cancelled()&&performance.now()-start<6500){
        const ok=display.current?.dataset.frame===String(Math.round(frameTime*f.fps/1000))
        const warm:{el:HTMLVideoElement;start:number;speed:number}[]=[]
        if(ok&&list.every(({item,ms})=>{
          if(!item.asset)return true
          const surface=source(item,ms)
          if(!surface)return false
          const el=surface.image
          if(!(el instanceof HTMLVideoElement))return true
          if(el.seeking)return false
          const speed=rateAt(item,ms)
          if(!item.freeze&&!item.reverse&&speed>=.25&&ms<item.length-1)warm.push({el,start:el.currentTime,speed})
          return true
        })){
          await new Promise(requestAnimationFrame)
          if(cancelled()||!warm.length)return
          return {
            release:()=>{for(const {el} of warm)el.pause()},
            roll:async()=>{
              // Warm the decoder behind the exact still for one source frame
              // and one compositor refresh. Measure how far it actually moved.
              await Promise.all(warm.map(({el,speed})=>{el.playbackRate=speed;return el.play()}))
              const initial=performance.now()
              const period=frameMS(f.fps)
              while(!cancelled()&&performance.now()-initial<Math.min(period,60))await new Promise(requestAnimationFrame)
              await new Promise(requestAnimationFrame)
              const {el,start,speed}=warm[0]
              return limit((el.currentTime-start)*1000/speed,0,Math.min(3*period,120))
            }
          }
        }
        await new Promise(r=>setTimeout(r,24))
      }
      if(!cancelled())throw Error('首帧尚未就绪，请等待画面或改用暂停录音。')
    }
    return ()=>{prepareVoice.current=null}
  },[app,ms,f,playing,segment,proxyKey,resolution])
  redraw.current=()=>{
    const canvas=display.current
    if(!canvas||app!=='studio'||(!playing&&nativeFrame.current&&!draft.current))return
    const interim=quick&&!draft.current
    const current=narrating?Math.min(length-1,take.current.at??px):px
    const list=layers(rows,interim?frameTime:current),frames=new Map<string,Surface>()
    const temp=draft.current
    if(temp)for(const layer of list)if(layer.item.id===temp.id)layer.item=temp
    for(const [key,ref] of streams.current){
      if(!list.some(v=>keyFor(v.item)===key)){free(ref);streams.current.delete(key)}
    }
    let waiting=false
    for(const {item,ms:dt} of list){
      const s=source(item,dt,interim)
      if(s)frames.set(item.id,s)
      else if(item.asset&&streams.current.has(keyFor(item)))waiting=true
    }
    if(waiting&&(playing||temp||interim))return
    const ctx=canvas.getContext('2d',{alpha:false})!
    painted(drawFrame(ctx,w,h,f.background,list,frames,kit),list.map(v=>v.item))
    if(narrating)take.current.painted=current
    if(interim)canvas.dataset.proxyFrame=String(Math.round(frameTime*f.fps/1000))
  }
  useLayoutEffect(()=>{
    if(!narrating||!playing||app!=='studio')return
    const draw=(t:number)=>{
      if(progress.current)progress.current.value=String(t)
      if(stamp.current)stamp.current.textContent=formatTime(t)
      redraw.current()
    }
    take.current.frame=draw
    draw(take.current.at??ms)
    return ()=>{take.current.frame=undefined}
  },[narrating,playing,app,take])
  // A paused monitor is a frame of the actual Rust render plan. Never let
  // callbacks from an older seek or proxy overwrite the displayed result.
  useEffect(()=>{
    nativeFrame.current=false
    setExact(false)
    if(display.current){
      display.current.removeAttribute('data-frame')
      display.current.removeAttribute('data-proxy-frame')
    }
    if(!api.native||app!=='studio'||!length||playing||segment)return
    for(const [key,ref] of streams.current){
      if(!quick||!key.endsWith(':proxy')){free(ref);streams.current.delete(key)}
      else if(ref.el instanceof HTMLVideoElement)ref.el.pause()
    }
    nativeFrame.current=!quick
    let obsolete=false
    const timer=window.setTimeout(async()=>{
      try{
        const value=await call<{id:string;stats:{frame:number;regions?:Painted[]}}>('studio.scrub',{film:f,at:px,resolution})
        if(obsolete)return
        const img=new Image()
        img.src=api.url!('scrub',value.id)
        await img.decode()
        const canvas=display.current
        if(obsolete||!canvas||draft.current)return
        nativeFrame.current=true
        canvas.getContext('2d',{alpha:false})!.drawImage(img,0,0,w,h)
        painted(value.stats.regions||[],layers(rows,value.stats.frame*1000/f.fps).map(v=>v.item))
        canvas.removeAttribute('data-proxy-frame')
        canvas.dataset.frame=String(value.stats.frame)
        typeset({film:f,at:ms,regions:value.stats.regions||[]})
        setExact(true)
      }catch{
        if(!obsolete){nativeFrame.current=false;warning(true);redraw.current()}
      }
    },32)
    return ()=>{obsolete=true;clearTimeout(timer)}
  },[app,px,f,length,resolution,playing,segment])
  useEffect(()=>()=>{
    ++serial.current
    if(api.native)for(const method of ['studio.scrub','studio.monitor'] as const)void call(method,{stop:true}).catch(()=>{})
  },[])
  useEffect(()=>{
    if(app!=='studio'){
      if(playing)play(false)
      for(const ref of streams.current.values())free(ref)
      streams.current.clear();kit.clear()
    }else if(quick&&nativeFrame.current&&!segment){
      for(const {item,ms:dt} of layers(rows,frameTime))if(item.kind==='video')source(item,dt,true)
    }else if(!narrating)redraw.current()
  },[app,ms,f,playing,w,h,proxyKey,narrating])
  useEffect(()=>()=>{for(const ref of streams.current.values())free(ref);streams.current.clear();kit.clear()},[])
  const toggle=()=>{
    if(!length)return
    if(ms>=length)time(0)
    play(!playing)
  }
  return <section className="monitor col" ref={wrap}>
    <header className="bar m-head">
      <span>预览</span>
      {large&&<small title="流畅模式按需创建最长边 960 像素的代理，导出使用原片。">{ready.length?'代理预览':jobs.some(j=>j?.state==='queued'||j?.state==='running')?'准备代理':'原片'}</small>}
      {exact&&<small title="使用成片合成器定位当前画面">精确帧</small>}
      {compat&&!exact&&<small title="当前系统无法原生播放该编码，使用 FFmpeg 低清帧预览。成片仍使用原片。">兼容预览</small>}
      <div className="row small-gap">
        {api.native&&<PreviewPanel resolution={resolution} proxy={proxy} choose={choose} replay={replay}/>}
        {api.native&&<button disabled={!length} title="从当前位置合成并播放最多 10 秒，包含字幕、变速、转场和混音" onClick={()=>void previewSegment()}>{segment?(segment.id?'返回时间线':'取消合成'):'合成预览'}</button>}
        <select aria-label="预览清晰度" value={resolution} onChange={e=>quality(+e.target.value)}>
          <option value="480">流畅</option><option value="960">标准</option><option value="1600">高清</option>
        </select>
        <IconButton title="收起两侧面板" active={view==='compact'} onClick={()=>setView(view==='compact'?'full':'compact')}><Expand/></IconButton>
        <IconButton title={view==='cinema'?'返回剪辑':'放大监视器'} onClick={()=>setView(view==='cinema'?'full':'cinema')}>{view==='cinema'?<Minimize2/>:<Maximize/>}</IconButton>
      </div>
    </header>
    <div className="viewbox grow">
      <canvas width={w} height={h} ref={display} onDoubleClick={screen} onPointerDown={drag} style={{aspectRatio:w+'/'+h}}/>
      <svg className="canvas-outline" ref={box} viewBox="0 0 1 1" preserveAspectRatio="none" aria-hidden="true"
        style={{width:'min(100%, '+w+'px, '+(100*w/h)+'cqh)',height:'min(100%, '+h+'px, '+(100*h/w)+'cqw)'}}>
        <polygon stroke="#00312a" strokeWidth="3" vectorEffect="non-scaling-stroke"/>
        <polygon stroke="#65f2d7" strokeWidth="1.5" vectorEffect="non-scaling-stroke"/>
      </svg>
      <HoverFrame rows={rows} blocked={!!segment}/>
      {segment?.id&&<Player key={segment.id} autoPlay controls playsInline muted={muted} src={mediaUrl(segment.id)}
        onEnded={()=>{if(segment.rest?.length)replay(segment.rest)}} onError={()=>{stopSegment();toast('无法播放合成预览',true)}}/>}
      {segment&&!segment.id&&<div className="monitor-empty">正在合成当前位置的画面和声音…</div>}
      {!length&&<div className="monitor-empty">将素材拖到这里或下方时间线</div>}
    </div>
    <input ref={progress} aria-label="预览进度" className="monitor-range" type="range" value={Math.min(shown,length)} min={0} max={Math.max(1,length)} step={1} onChange={e=>seek(+e.target.value)}/>
    <div className="monitor-controls bar">
      <div className="film-clock"><strong ref={stamp}>{formatTime(shown)}</strong><small> / {formatTime(length)}</small></div>
      <div className="row small-gap">
        <IconButton title="回到开头" onClick={()=>seek(0)}><SkipBack/></IconButton>
        <IconButton title="上一帧 ←" onClick={()=>seek(atFrame(ms-frameMS(f.fps),f.fps))}><ChevronsLeft/></IconButton>
        <IconButton title={playing?'暂停 空格':'播放 空格'} css="play-main" disabled={!length} onClick={toggle}>{playing?<Pause fill="currentColor"/>:<Play fill="currentColor"/>}</IconButton>
        <IconButton title="下一帧 →" onClick={()=>seek(Math.min(length,atFrame(ms+frameMS(f.fps),f.fps)))}><ChevronsRight/></IconButton>
      </div>
      <div className="row small-gap"><div className="sound-meter"><i ref={meter}/></div><IconButton title={narrating?'录音时静音':muted?'恢复监听':'预览静音'} onClick={()=>mute(!muted)}>{muted||narrating?<VolumeX/>:<Volume2/>}</IconButton></div>
    </div>
  </section>
}
