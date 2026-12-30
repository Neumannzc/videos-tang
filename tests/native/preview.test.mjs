import {test} from 'node:test'
import assert from 'node:assert/strict'
import {playPreview} from '../../apps/desktop/renderer/preview.ts'

function drive(t){
  t.mock.timers.enable({apis:['setTimeout']})
  const video={
    src:'file-a',paused:true,currentTime:2,readyState:4,isConnected:true,ownerDocument:{hidden:false},
    plays:0,pauses:0,errors:0,
    play(){this.plays++;this.paused=false;return Promise.resolve()},
    pause(){this.pauses++;this.paused=true}
  }
  const cancel=playPreview(video,()=>{video.errors++})
  const pass=async()=>{await Promise.resolve();t.mock.timers.tick(3000)}
  return {video,cancel,pass}
}

test('预览在定位后的时钟停滞时只恢复一次，第二次失败转兼容预览',async t=>{
  const {video,pass}=drive(t)
  await pass()
  assert.deepEqual([video.currentTime,video.plays,video.pauses,video.errors],[2,2,1,0])
  await pass()
  await pass()
  assert.deepEqual([video.currentTime,video.plays,video.pauses,video.errors],[2,2,2,1])
})

test('恢复后时钟前进，不重复播放或报错',async t=>{
  const {video,pass}=drive(t)
  await pass()
  await Promise.resolve()
  video.currentTime=2.15
  await pass()
  assert.deepEqual([video.plays,video.pauses,video.errors],[2,1,0])
})

test('播放正常、主动暂停、缓冲、换片、隐藏和关闭都不会触发恢复',async t=>{
  t.mock.timers.enable({apis:['setTimeout']})
  for(const changed of [{currentTime:3},{paused:true},{readyState:2},{src:'file-b'},{isConnected:false},
                          {seeking:true},{ended:true},{ownerDocument:{hidden:true}},{error:true}]){
    let calls=0
    const el={src:'file-a',isConnected:true,paused:false,currentTime:2,readyState:4,ownerDocument:{hidden:false},
              play(){calls++;return Promise.resolve()},pause(){calls++}}
    playPreview(el,()=>{calls++})
    await Promise.resolve()
    Object.assign(el,changed)
    t.mock.timers.tick(4000)
    assert.equal(calls,1,JSON.stringify(changed))
  }
})

test('切换请求后，旧的异步播放结果不能让视频重新播放',async t=>{
  const {video,pass,cancel}=drive(t)
  cancel()
  await pass()
  assert.deepEqual([video.plays,video.pauses,video.errors],[1,0,0])
})
