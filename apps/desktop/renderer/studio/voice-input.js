// A zero-output AudioWorklet. Sample numbers share the AudioContext clock
// with the picture. Transfer Int16 blocks instead of retaining live streams.
class NarrationInput extends AudioWorkletProcessor {
  constructor(){
    super()
    this.start=Infinity
    this.max=Infinity
    this.count=0
    this.discontinuous=false
    this.done=false
    this.seen=false
    this.buffer=new Int16Array(2048)
    this.used=0
    this.port.onmessage=({data})=>{
      if(data.finish){
        this.flush()
        this.done=true
        this.port.postMessage({done:this.count})
      }else if(data.start!=null){
        this.start=data.start
        this.max=data.frames
      }
    }
  }
  flush(){
    if(!this.used)return
    const block=this.buffer.subarray(0,this.used)
    this.port.postMessage({block},[this.buffer.buffer])
    this.buffer=new Int16Array(2048)
    this.used=0
  }
  process(inputs){
    if(this.done)return false
    if(this.count>=this.max)return true
    const mono=inputs[0]?.[0]
    if(!mono){
      if(this.count>0){this.port.postMessage({error:true});this.done=true;return false}
      return true
    }
    if(!this.seen){
      this.seen=true
      this.port.postMessage({ready:true})
    }
    let offset=0
    if(!this.count){
      if(currentFrame+mono.length<=this.start)return true
      this.start=Math.max(currentFrame,this.start)
      offset=this.start-currentFrame
      this.port.postMessage({started:this.start})
    }else if(!this.discontinuous&&currentFrame!==this.start+this.count){
      // Keep all received samples. Neither silence nor a time stretch can
      // recover a missing block or establish the intended alignment.
      this.discontinuous=true
      this.port.postMessage({clockError:true})
    }
    for(let k=offset;k<mono.length&&this.count<this.max;k++){
      const sample=Math.max(-1,Math.min(1,mono[k]))
      this.buffer[this.used++]=Math.round(sample*(sample<0?32768:32767))
      this.count++
      if(this.used===this.buffer.length)this.flush()
    }
    if(this.count===this.max)this.port.postMessage({limit:true})
    return true
  }
}
registerProcessor('narration-input',NarrationInput)
