import {ids,type Film} from '../../../packages/studio/model'
import {api} from './common'

// Only one poll can be in flight. A retired component must never stop its
// replacement, including when unmounting during the first mix.
export function monitorAudio(film:Film,start:number,end:number,speed:number,
  volume:()=>number,update:(at:number,level:number)=>void,error:(message:string)=>void){
  const id=ids()
  let closed=false,timer=0
  const send=api.monitor!
  const stop=()=>{
    if(closed)return
    closed=true
    window.clearTimeout(timer)
    void send({op:'stop',id}).catch(()=>{})
  }
  const fail=(cause:unknown)=>{
    if(closed)return
    stop()
    error(cause instanceof Error?cause.message:String(cause))
  }
  const poll=async()=>{
    if(closed)return
    try{
      const state=await send({op:'poll',id,volume:volume()})
      if(closed||!state)return
      update(state.at,state.level)
      if(state.at>=end)stop()
      else timer=window.setTimeout(poll,16)
    }catch(e){fail(e)}
  }
  void send({op:'start',id,film,start:Math.round(start),end,speed,volume:volume()}).then(poll,fail)
  return stop
}
