import {parseSubtitles,serializeCues} from '../../packages/studio/subtitles'
// Deliver only the narrow application bridge to React. No path or process API.
;(() => {
  const {core,event}=window.__TAURI__
  const listeners=new Set()
  let cursor=0,busy=false,generation=0,scope='',nativePreview=false
  function publish(m){for(const cb of listeners)cb(m)}
  async function call(method,args={}){
    const start=generation
    try{
      if(method==='studio.saveSubs'){
        if(!Array.isArray(args.cues)||args.cues.length>10000||!['srt','vtt','ass'].includes(args.format))throw new Error('字幕格式无效')
        args={name:args.name,format:args.format,text:serializeCues(args.cues,args.format)}
      }
      if(method==='studio.record'&&args.bytes instanceof Uint8Array){
        const {bytes,reference,leadMs}=args
        const check=reference instanceof Uint8Array&&reference.length>=25&&reference.length<=32*1024*1024
          &&Number.isInteger(leadMs)&&leadMs>=0&&leadMs<=8000
        const token=await core.invoke('recording',{parts:bytes.length,...check&&{referenceParts:reference.length}})
        const send=async(data,headers)=>{
          for(let k=0;k<data.length;k+=262144)
            await core.invoke('record_chunk',data.slice(k,k+262144),{headers:{'X-Recording':token,...headers}})
        }
        await send(bytes)
        args={token}
        if(check){
          try{
            await send(reference,{'X-Reference':'1'})
            args.leadMs=leadMs
          }catch{/* Save the complete primary even if the optional reference failed. */}
        }
      }
      const v=await core.invoke('desktop',{method,args})
      if(method==='studio.importSubs'&&v){
        const b=Uint8Array.from(atob(v),c=>c.charCodeAt(0))
        let text
        try{text=new TextDecoder(b[0]===255&&b[1]===254?'utf-16le':'utf-8',{fatal:true}).decode(b)}
        catch{text=new TextDecoder('gb18030').decode(b)}
        return parseSubtitles(text)
      }
      if(method==='studio.sound'&&typeof v.samples==='string'){
        v.samples=new Float32Array(Uint8Array.from(atob(v.samples),c=>c.charCodeAt(0)).buffer)
      }
      // A request issued before a workspace change may finish after it.
      // Its caller can discard the result, but must not lose the new scope.
      if(v&&(method==='workspace'||(method==='snapshot'&&start===generation))){
        if(method==='workspace'){generation++;cursor=0}
        scope=v.mediaScope||''
        nativePreview=v.nativePreview===true
        if(v.sequence&&!cursor)cursor=v.sequence
      }
      return v
    }catch(err){throw new Error(typeof err==='string'?err:String(err))}
  }
  window.tang=Object.freeze({
    call,listen(cb){listeners.add(cb);return ()=>listeners.delete(cb)},
    native:true,
    get nativePreview(){return nativePreview},
    monitor:args=>core.invoke('monitor_audio',{args:{...args,scope}}),
    url:(kind,id,at)=>(kind==='thumb'||kind==='poster'||kind==='image'||kind==='scrub'||kind==='frame'||kind==='motion'?'thumb':'tangmedia')+'://localhost/'+scope+'/'+kind+'/'+id+(at===undefined?'':'?at='+Math.round(at))
  })
  event.listen('tang-event',m=>publish(m.payload)).catch(console.warn)
  async function tick(){
    if(busy||!listeners.size||!cursor)return
    busy=true
    const start=generation
    try{
      const rows=await call('events',{after:cursor})
      if(start!==generation)return
      if(rows.reset)publish({event:'refresh'})
      else for(const m of rows.events)publish(m)
      cursor=rows.sequence
    }catch{if(start===generation)publish({event:'refresh'})}
    finally{busy=false}
  }
  const poll=setInterval(tick,280)
  window.addEventListener('pagehide',()=>clearInterval(poll),{once:true})
  window.addEventListener('tang-ready',ev=>{cursor=ev.detail||cursor})
  window.addEventListener('keydown',e=>{
    if(!e.ctrlKey&&!e.metaKey)return
    const action=({'+':'zoomIn','=':'zoomIn','-':'zoomOut','0':'reset'})[e.key.toLowerCase()]
    if(action){e.preventDefault();void call('window',{action})}
  })
})()
