import {test} from 'node:test'
import assert from 'node:assert/strict'
import {runInNewContext} from 'node:vm'
import {build} from 'esbuild'

const bundle=await build({
  entryPoints:['apps/desktop/native.js'],bundle:true,write:false,format:'iife',platform:'browser'
})

function bridge(invoke){
  let tick
  const window={
    __TAURI__:{core:{invoke},event:{listen:async()=>{}}},
    addEventListener(){}
  }
  runInNewContext(bundle.outputFiles[0].text,{window,console,Uint8Array,setInterval(fn){tick=fn}})
  const events=[]
  window.tang.listen(m=>events.push(m))
  return {api:window.tang,tick,events}
}

test('切换工作区后，迟到的旧快照不能覆盖新媒体地址和预览设置',async()=>{
  const old=Promise.withResolvers()
  const {api}=bridge((_,{method})=>method==='snapshot'?old.promise:
    {sequence:100,mediaScope:'new',nativePreview:true})
  const pending=api.call('snapshot')
  await api.call('workspace')
  old.resolve({sequence:20,mediaScope:'old',nativePreview:false})
  await pending
  assert.equal(api.url('file','item'),'tangmedia://localhost/new/file/item')
  assert.equal(api.nativePreview,true)
})

test('切换工作区后丢弃旧轮询的错误，从新工作区序号继续读取',async()=>{
  const previous=Promise.withResolvers()
  const {api,tick,events}=bridge((_,{method,args})=>{
    if(method==='snapshot')return {sequence:10,mediaScope:'old'}
    if(method==='workspace')return {sequence:100,mediaScope:'new'}
    if(args.after===10)return previous.promise
    assert.equal(args.after,100)
    return {sequence:101,events:[{event:'job',data:1}]}
  })
  await api.call('snapshot')
  const pending=tick()
  await api.call('workspace')
  previous.reject(Error('已关闭'))
  await pending
  await tick()
  assert.deepEqual(events.map(m=>m.event),['job'])
})

test('跟录参考和原声分别分块，只有完整传输后才请求校验',async()=>{
  const calls=[]
  const {api}=bridge((method,data,options)=>{
    if(method==='record_chunk')calls.push([options.headers['X-Recording'],options.headers['X-Reference'],data.length,data[0]])
    else calls.push([method,JSON.parse(JSON.stringify(data))])
    return 'take'
  })
  await api.call('studio.record',{bytes:new Uint8Array(262145).fill(2),reference:new Uint8Array(262158).fill(3),leadMs:167})
  assert.deepEqual(calls,[
    ['recording',{parts:262145,referenceParts:262158}],
    ['take',undefined,262144,2],['take',undefined,1,2],
    ['take','1',262144,3],['take','1',14,3],
    ['desktop',{method:'studio.record',args:{token:'take',leadMs:167}}]
  ])
})

test('参考上传失败仍保存原声，原声不完整时停止提交',async()=>{
  const submitted=[]
  let failPrimary=false
  const {api}=bridge((method,data,options)=>{
    if(method==='recording')return 'abc'
    if(method==='record_chunk'&&(failPrimary||options.headers['X-Reference']))throw Error('写入失败')
    if(method==='desktop')submitted.push({...data.args})
  })
  const bytes=new Uint8Array(256)
  await api.call('studio.record',{bytes,reference:bytes,leadMs:123})
  await api.call('studio.record',{bytes})
  failPrimary=true
  await assert.rejects(api.call('studio.record',{bytes,reference:bytes,leadMs:123}),/写入失败/)
  assert.deepEqual(submitted,[{token:'abc'},{token:'abc'}])
})
