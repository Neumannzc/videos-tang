import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {runInNewContext} from 'node:vm'

const script=readFileSync('apps/desktop/renderer/studio/voice-input.js','utf8')
function take(positions,start,frames){
  const events=[]
  let Processor
  const scope={
    AudioWorkletProcessor:class{
      constructor(){this.port={postMessage:m=>events.push(m)}}
    },
    registerProcessor(name,ctor){
      assert.equal(name,'narration-input')
      Processor=ctor
    }
  }
  runInNewContext(script,scope)
  const input=new Processor()
  input.port.onmessage({data:{start,frames}})
  for(const [index,position] of positions.entries()){
    scope.currentFrame=position
    input.process([[new Float32Array(128).fill((index+1)/32)]])
  }
  input.port.onmessage({data:{finish:true}})
  assert.equal(events.at(-1).done,frames)
  assert.equal(events.filter(m=>m.limit).length,1)
  return {
    start:events.find(m=>m.started!=null).started,
    warnings:events.filter(m=>m.clockError).length,
    blocks:events.filter(m=>m.block).map(m=>Array.from(m.block))
  }
}

test('跟录跨块起止和末块截取保持连续，不误报时钟中断',()=>{
  const {start,warnings,blocks}=take(Array.from({length:21},(_,i)=>128*i),176,2200)
  assert.equal(start,176)
  assert.equal(warnings,0)
  assert.deepEqual(blocks.map(b=>b.length),[2048,152])
  assert.deepEqual(blocks[0].slice(79,81),[2048,3072])
  assert.equal(blocks[1].at(-1),Math.round(19/32*32767))
})

for(const [name,positions] of [['跳过',[0,128,384,512]],['重复',[0,128,128,256]]]){
  test('跟录采样块'+name+'时只警告一次并保留收到的全部样本',()=>{
    const {warnings,blocks}=take(positions,0,512)
    assert.equal(warnings,1)
    assert.deepEqual(blocks.flat(),positions.flatMap((_,i)=>Array(128).fill((i+1)*1024)))
  })
}
