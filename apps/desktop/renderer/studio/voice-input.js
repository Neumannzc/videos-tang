// A zero-output AudioWorklet. Sample numbers share the AudioContext clock
// with the picture. Transfer Int16 blocks instead of retaining live streams.
class NarrationInput extends AudioWorkletProcessor {
  constructor(){
    super()
    this.start=Infinity
    this.max=Infinity
    this.count=0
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
    const mono=inputs[0]?.[0]
    if(!mono){
      if(this.count>0){this.port.postMessage({error:true});this.done=true;return false}
      return true
    }
    if(!this.seen){
      this.seen=true
      this.port.postMessage({ready:true})
    }
    if(currentFrame+mono.length<=this.start||this.count>=this.max)return true
    if(!this.count){
      this.start=Math.max(currentFrame,this.start)
      this.port.postMessage({started:this.start})
    }
    for(let k=Math.max(0,this.start-currentFrame);k<mono.length&&this.count<this.max;k++){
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
