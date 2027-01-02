import {useEffect,useRef,useState} from 'react'
import {Mic,Square} from 'lucide-react'
import {Checkbox,call,clock,desk,useWindowKeydown,Spinner,type Asset} from '../common'
import {cutDesk,type PreparedTake} from './cut'
import {beforeLeaving} from './saving'

// 48 kHz, mono, 16-bit PCM stays below the desktop's 96 MiB recording cap.
const rate=48000,maximum=17*60*1000,checkAfter=8000
function wave(blocks:Int16Array[],frames:number){
  const bytes=new Uint8Array(44+frames*2),view=new DataView(bytes.buffer)
  const word=(at:number,n:number)=>view.setUint16(at,n,true)
  const size=(at:number,n:number)=>view.setUint32(at,n,true)
  const tag=(at:number,s:string)=>bytes.set(new TextEncoder().encode(s),at)
  tag(0,'RIFF');size(4,bytes.length-8);tag(8,'WAVEfmt ');size(16,16)
  word(20,1);word(22,1);size(24,rate);size(28,rate*2);word(32,2);word(34,16)
  tag(36,'data');size(40,frames*2)
  const out=new Int16Array(bytes.buffer,44)
  let k=0
  for(const block of blocks){
    if(k>=frames)break
    out.set(block.subarray(0,frames-k),k)
    k+=block.length
  }
  if(k<frames)throw Error('录音采样不完整。')
  return bytes
}

// A Worklet can receive delayed microphone samples even with a continuous
// frame counter. Compare against the same authorized track, never a second
// device. The reference is optional and is discarded on cancellation.
function startReference(stream:MediaStream){
  try{
    const recorder=new MediaRecorder(stream,{mimeType:'audio/webm;codecs=opus',audioBitsPerSecond:128000})
    const parts:Blob[]=[]
    let size=0,valid=true
    const discard=()=>{valid=false;parts.length=0}
    recorder.onerror=discard
    recorder.ondataavailable=e=>{
      if(!valid||!e.data.size)return
      size+=e.data.size
      if(size>32*1024*1024){discard();return}
      parts.push(e.data)
    }
    const started=performance.now()
    recorder.start(100)
    return {started,stop(keep=false){
      if(recorder.state==='inactive')return
      if(!keep||!valid){
        discard()
        try{recorder.stop()}catch{/* The input may have ended already. */}
        return
      }
      return new Promise<Uint8Array|undefined>(resolve=>{
        const timer=window.setTimeout(()=>{discard();resolve(undefined)},3000)
        recorder.onstop=async()=>{
          try{
            resolve(valid&&size>=25?new Uint8Array(await new Blob(parts).arrayBuffer()):undefined)
          }catch{resolve(undefined)}
          finally{clearTimeout(timer);discard()}
        }
        recorder.stop()
      }).catch(()=>undefined)
    }}
  }catch{return undefined}
}

type Recording=Asset&{voiceSync?:{status:'stable'|'review'|'aligned'|'unchecked';driftMs?:number}}
type Capture={dispose:()=>void;finish:(libraryOnly?:boolean)=>void}
export function Voice({close}:{close:()=>void}){
  const c=cutDesk(),{app,toast,refresh}=desk()
  const [at]=useState(c.ms),[follow,choose]=useState(false)
  const [elapsed,update]=useState(0),[phase,set]=useState<'ready'|'asking'|'running'|'writing'>('ready')
  const [error,show]=useState('')
  const [warning,warn]=useState<''|'delay'|'clock'>('')
  const meter=useRef<HTMLMeterElement>(null)
  const active=useRef<Capture|null>(null)
  const cancel=()=>{
    if(phase==='writing')return
    active.current?.dispose()
    c.play(false);c.following(false);c.seek(at);close()
  }
  useEffect(()=>()=>{active.current?.dispose()},[])
  useEffect(()=>beforeLeaving(async()=>!active.current),[])
  useEffect(()=>{
    if(app==='studio'||phase==='writing')return
    // Stop capture on a window switch, but keep the take. Only an explicit
    // finish in the editor should change the timeline.
    if(phase==='running')active.current?.finish(true)
    else cancel()
  },[app])
  useWindowKeydown(e=>{
    if(e.key==='Escape'&&app==='studio'&&!e.defaultPrevented&&!e.isComposing&&!document.querySelector('.desktop>.shade'))cancel()
  })
  const start=async()=>{
    if(active.current)return
    set('asking');show('');update(0);warn('')
    let delayed=false,discontinuous=false,libraryOnly=false
    let prepared:PreparedTake|undefined
    let reference:ReturnType<typeof startReference>,leadMs=-1
    let stream:MediaStream|undefined,audio:AudioContext|undefined,node:AudioWorkletNode|undefined,record:MediaRecorder|undefined
    let raf=0,timer=0,deadline=0,finished=false,disposed=false
    const alive=()=>!disposed&&active.current===session
    const release=()=>{
      clearTimeout(deadline);clearInterval(timer);cancelAnimationFrame(raf)
      c.take.current.at=undefined;c.take.current.lead=undefined;c.take.current.painted=undefined
      prepared?.release();prepared=undefined
      if(node){node.port.onmessage=null;node.port.close();node.disconnect();node=undefined}
      reference?.stop();reference=undefined
      if(record){
        record.ondataavailable=record.onerror=record.onstop=null
        if(record.state!=='inactive')record.stop()
        record=undefined
      }
      stream?.getTracks().forEach(t=>{t.onended=t.onmute=null;t.stop()})
      if(audio&&audio.state!=='closed')void audio.close().catch(()=>{})
      audio=undefined
    }
    const session:Capture={
      dispose:()=>{disposed=true;active.current=null;release()},
      finish:()=>{}
    }
    active.current=session
    const fail=(reason:string)=>{
      if(!alive())return
      session.dispose();c.play(false);c.following(false);c.seek(at)
      show(reason);set('ready')
      if(libraryOnly)toast('切换窗口后未能保存旁白。'+reason,true)
    }
    const write=async(bytes:Uint8Array,guide?:Promise<Uint8Array|undefined>)=>{
      if(!alive())return
      set('writing')
      release();c.play(false);c.following(false)
      try{
        const companion=await guide
        if(!alive())return
        const a=await call<Recording>('studio.record',companion?{bytes,reference:companion,leadMs}:{bytes})
        await refresh()
        if(!alive())return
        const status=a.voiceSync?.status
        const review=libraryOnly||discontinuous||status==='review'
        const unchecked=follow&&(bytes.length-44)>=checkAfter*96&&(!status||status==='unchecked')
        if(review)c.seek(at)
        const inserted=!review&&c.add(a,at)
        session.dispose();close()
        toast(discontinuous?'录音时钟中断，已保存到个人素材库，未自动插入。请回听核对。':
          status==='review'?'跟录有时间偏差，原声已保存到个人素材库，未自动插入。请回听核对。':
          status==='aligned'?'检测到跟录偏移，已将同一麦克风的同步录音'+(inserted?'插入时间线':'保存到个人素材库')+'。请回听核对。':
          libraryOnly?'切换窗口已停止录音，旁白已保存到个人素材库，未插入时间线。':
          !inserted?'录音已保存到个人素材库，请手动添加。':
          unchecked?'旁白已插入，未能核对录音时钟，请回听开头和结尾。':
          delayed?'旁白已插入。跟录时画面出现延迟，请回放核对。':
          follow?'旁白已插入，请回放核对开头和结尾的声画同步。':
          '旁白已保存到个人素材库并插入时间线',discontinuous||status==='review'||(!inserted&&!libraryOnly)||delayed||unchecked)
      }catch(e){fail((e as Error).message)}
    }
    const arm=(ms:number,message:string)=>{
      clearTimeout(deadline);deadline=window.setTimeout(()=>fail(message),ms)
    }
    const interrupted=()=>{if(!finished)fail('录音设备已中断，本次未插入。请检查麦克风。')}
    try{
      if(!await c.save())throw Error('请先保存当前工程。')
      if(!alive())return
      if(follow){
        if(!c.prepareVoice.current||c.length-at<100)throw Error('请定位到可播放的画面。')
        prepared=await c.prepareVoice.current(()=>!alive())
        if(!alive())return
      }
      await call('studio.microphone')
      if(!alive())return
      arm(15000,'未能打开麦克风，请检查权限。')
      stream=await navigator.mediaDevices.getUserMedia({audio:{echoCancellation:true,noiseSuppression:true},video:false})
      if(!alive()){stream.getTracks().forEach(t=>t.stop());return}
      const track=stream.getAudioTracks()[0]
      if(!track||track.readyState!=='live')throw Error('没有可用的输入设备。')
      track.onended=interrupted;track.onmute=interrupted
      if(follow&&c.length-at>=checkAfter)reference=startReference(stream)
      audio=new AudioContext({sampleRate:rate})
      await audio.resume()
      if(!alive())return
      const inlet=audio.createMediaStreamSource(stream),meterNode=audio.createAnalyser()
      inlet.connect(meterNode);meterNode.fftSize=512
      const data=new Uint8Array(512)
      const sampleMeter=()=>{
        meterNode.getByteTimeDomainData(data)
        if(meter.current)meter.current.value=Math.max(...data)-128
      }
      if(follow){
        if(!audio.audioWorklet||audio.sampleRate!==rate)throw Error('当前音频环境不支持跟画面，请使用暂停录音。')
        await audio.audioWorklet.addModule(new URL('voice-input.js',document.baseURI).href)
        if(!alive())return
        node=new AudioWorkletNode(audio,'narration-input',{channelCount:1,channelCountMode:'explicit',outputChannelCount:[1]})
        const blocks:Int16Array[]=[],max=Math.min(maximum,c.length-at)*rate/1000
        let origin=-1,stopAt=0,lastFrame=-1,nextUI=0
        const samples=()=>Math.max(0,Math.min(max,Math.round(audio!.currentTime*rate)-origin))
        const tick=()=>{
          if(!alive()||finished||origin<0)return
          const now=samples()*1000/rate,frame=Math.floor(now*c.film.fps/1000)
          if(frame!==lastFrame){
            const t=at+Math.round(now)
            if(!delayed&&t-(c.take.current.painted??at)>Math.max(160,4000/c.film.fps)){
              delayed=true
              if(!discontinuous)warn('delay')
            }
            c.take.current.at=t
            c.take.current.frame?.(t)
            c.take.current.needle?.(t)
            if(now>=nextUI){c.time(t);nextUI=now+240}
            lastFrame=frame
          }
          raf=requestAnimationFrame(tick)
        }
        session.finish=(saveOnly=false)=>{
          if(!alive()||finished||origin<0)return
          libraryOnly=saveOnly
          finished=true;stopAt=samples()
          c.play(false);c.time(at+Math.round(stopAt*1000/rate));c.following(false)
          set('writing');clearInterval(timer)
          arm(5000,'未收到最后一段录音。')
          node?.port.postMessage({finish:true})
        }
        node.onprocessorerror=()=>fail('采集设备停止响应，请重试暂停录音。')
        node.port.onmessage=({data})=>{
          if(!alive())return
          if(data.error){interrupted();return}
          if(data.clockError){discontinuous=true;warn('clock')}
          if(data.ready)void (async()=>{
            try{
              const lead=await prepared?.roll()
              if(!alive())return
              c.take.current.lead=lead
              node!.port.postMessage({start:Math.ceil(audio!.currentTime*rate/128+2)*128,frames:max})
            }catch{fail('静音预播放失败，请重试或改用暂停录音。')}
          })()
          if(data.started!=null){
            origin=data.started;clearTimeout(deadline)
            if(reference)leadMs=Math.round(performance.now()-reference.started+1000*(origin/rate-audio!.currentTime))
            c.take.current.at=at
            c.following(true);c.play(true);set('running')
            timer=window.setInterval(()=>{update(samples()*1000/rate);sampleMeter()},100)
            tick()
          }
          if(data.block)blocks.push(data.block)
          if(data.limit)session.finish()
          if(data.done!=null){
            if(stopAt-data.done>rate/c.film.fps)discontinuous=true
            const frames=discontinuous?data.done:Math.min(stopAt,data.done)
            if(frames<rate*.08){fail('录音时间太短。');return}
            const guide=reference?.stop(!discontinuous&&frames>=checkAfter*rate/1000&&leadMs>=0&&leadMs<=8000)
            reference=undefined
            try{void write(wave(blocks,frames),guide)}catch(e){fail((e as Error).message)}
          }
        }
        arm(8000,'等待首个音频块超时，可重试暂停录音。')
        // The processor emits only silence. The captured track is never monitored.
        inlet.connect(node);node.connect(audio.destination)
      }else{
        const recorder=record=new MediaRecorder(stream,{mimeType:'audio/webm;codecs=opus',audioBitsPerSecond:128000})
        const parts:Blob[]=[]
        const origin=performance.now()
        session.finish=(saveOnly=false)=>{
          if(!alive()||finished)return
          libraryOnly=saveOnly
          finished=true;set('writing')
          arm(5000,'录音没有正常结束。')
          recorder.stop()
        }
        recorder.ondataavailable=e=>{if(e.data.size)parts.push(e.data)}
        recorder.onerror=()=>fail('录音失败，请重试。')
        recorder.onstop=async()=>{
          if(!finished){interrupted();return}
          try{await write(new Uint8Array(await new Blob(parts).arrayBuffer()))}
          catch(e){fail((e as Error).message)}
        }
        recorder.start(500);clearTimeout(deadline);set('running')
        timer=window.setInterval(()=>{
          const ms=performance.now()-origin
          if(ms>=3599000){session.finish();return}
          update(ms);sampleMeter()
        },100)
      }
    }catch(e){fail('无法开始录音。'+(e as Error).message)}
  }
  return <header className="cut-header bar voice-bar">
    <div className="row"><Mic/><strong>录制旁白</strong>
      <label className="tick row small-gap" title="静音跟画面录音，最长 17 分钟。使用同一麦克风的临时录音在本机核对时间，必要时校正。高负载下建议分段录制。">
        <Checkbox aria-label="跟画面录音" disabled={phase!=='ready'||c.length-at<100} checked={follow} change={choose}/>
        跟画面 · 试用
      </label>
    </div>
    {error?<small role="alert" className="negative selectable ellipsis" title={error}>{error}</small>:
      warning?<small role="status" className="caution ellipsis">{warning==='clock'?'录音时钟中断 · 仅保存至素材库':'画面有延迟 · 录完请回放核对'}</small>:
      <small className="voice-position">从 {clock(at,true)} 插入 · {follow?'高负载时声画可能不同步 · 最多 17 分钟':'暂停录音'}</small>}
    <div className="voice-monitor"><strong>{clock(elapsed,true)}</strong><meter ref={meter} min="0" max="120"/></div>
    <div className="row">
      <button className="btn small" disabled={phase==='writing'} onClick={cancel}>取消</button>
      <button className="btn small primary" disabled={phase==='writing'||phase==='asking'}
        onClick={()=>phase==='running'?active.current?.finish():void start()}>
        {phase==='running'?<><Square fill="currentColor"/>{warning==='clock'?'完成并保存':'完成并插入'}</>:phase==='ready'?'开始录音':<><Spinner/>{phase==='writing'?'保存中':'准备中'}</>}</button>
    </div>
  </header>
}
