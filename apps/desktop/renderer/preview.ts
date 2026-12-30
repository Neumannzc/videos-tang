import {useEffect,useRef} from 'react'

type Cue={video:HTMLVideoElement;time:number;positioned:boolean}

// Some WebKit backends can deliver "playing" after a seek without advancing
// the clock. Retry only a stationary, fully buffered local stream. Never
// restart a user pause, a replaced source or a detached player.
export function playPreview(video:HTMLVideoElement,onError:()=>void){
  let active=true,check:ReturnType<typeof setTimeout>|undefined
  const source=video.src
  const current=()=>active&&video.isConnected&&video.src===source
  const resume=async(retry:boolean)=>{
    try{
      await video.play()
      if(!current()||video.paused)return
      const at=video.currentTime
      check=setTimeout(()=>{
        if(!current()||video.ownerDocument.hidden||video.paused||video.ended||video.error||video.seeking||video.readyState<3||
           Math.abs(video.currentTime-at)>.001)return
        video.pause()
        if(!retry){onError();return}
        video.currentTime=at
        void resume(false)
      },3000)
    }catch(e){
      if(current()&&(e as Error).name!=='AbortError')onError()
    }
  }
  void resume(true)
  return ()=>{active=false;clearTimeout(check)}
}

// WebKitGTK can report playing while the clock is stopped if the first seek
// precedes preroll. Wait for data before seeking. A start at 0 is direct.
export function usePreview(onError:()=>void){
  const pending=useRef<Cue|undefined>(undefined)
  const queued=useRef<HTMLVideoElement|undefined>(undefined)
  const cancelCheck=useRef<(()=>void)|undefined>(undefined)
  useEffect(()=>()=>cancelCheck.current?.(),[])
  const cue=(video:HTMLVideoElement)=>pending.current?.video===video?pending.current:undefined
  const applySpeed=(video:HTMLVideoElement)=>{
    if(queued.current===video||video.defaultPlaybackRate===video.playbackRate)return
    queued.current=video
    requestAnimationFrame(()=>{
      if(queued.current!==video)return
      queued.current=undefined
      if(!video.isConnected||video.paused||video.seeking||video.readyState<3)return
      if(video.defaultPlaybackRate!==video.playbackRate)video.playbackRate=video.defaultPlaybackRate
    })
  }
  const play=(video:HTMLVideoElement)=>{
    pending.current=undefined
    cancelCheck.current?.()
    cancelCheck.current=playPreview(video,onError)
  }
  const ready=(video:HTMLVideoElement)=>{
    const request=cue(video)
    if(video.seeking||video.readyState<3)return
    if(!request){
      if(!video.paused)applySpeed(video)
      return
    }
    if(!request.positioned&&Math.abs(video.currentTime-request.time)>.0005){
      request.positioned=true
      video.currentTime=request.time
      return
    }
    play(video)
  }
  const start=(video:HTMLVideoElement,time:number)=>{
    cancelCheck.current?.()
    const different=video.playbackRate!==video.defaultPlaybackRate
    if(!different&&!time&&!video.readyState&&!cue(video)){
      play(video)
      return
    }
    pending.current={video,time,positioned:false}
    if(different||video.readyState<3){
      video.pause()
      video.preload='auto'
      video.load()
      return
    }
    ready(video)
  }
  const pause=(video:HTMLVideoElement)=>{
    const time=cue(video)?.time??video.currentTime
    cancelCheck.current?.()
    pending.current=undefined
    video.pause()
    return time
  }
  const speed=(video:HTMLVideoElement,value:number)=>{
    if(video.defaultPlaybackRate===value)return
    video.defaultPlaybackRate=value
    // Choosing before the first play must take effect synchronously. In a
    // paused decoder a live rate change can leave the media clock stopped.
    // Apply it on the next start instead. Merge rapid choices during play.
    if(!video.paused)applySpeed(video)
    else if(!video.readyState)video.playbackRate=value
    else {
      const request=cue(video)
      if(request)start(video,request.time)
    }
  }
  return {cue,start,ready,pause,speed}
}
