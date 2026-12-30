import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {duplicateCreation,submittedProductions,textToolNotice} from '../../apps/desktop/renderer/chat-message.ts'

const raw=JSON.stringify({name:'production_status',arguments:{id:'unverified'}})

test('进度查询文字可折叠，不显示参数作为工作台的操作结果',()=>{
  const hint=textToolNotice(raw)
  assert.match(hint,/没有执行「查询制作进度」/)
  assert.match(hint,/制作中心/)
  assert.doesNotMatch(hint,/unverified/)
  for(const v of [raw,' <tool_call>\n'+raw+'\n</tool_call> ','```JSON\r\n'+raw+'\r\n```','~~~\n'+raw+'\n~~~']){
    assert.equal(textToolNotice(v),hint)
  }
})

test('两类模型工具消息以纯文本出现时均不宣布成功',()=>{
  const args={action:'approve',id:'<script>',revision:1}
  const fn={name:'control_video',arguments:JSON.stringify(args)}
  const hint=textToolNotice(JSON.stringify(fn))
  assert.match(hint,/没有执行「控制制作任务」/)
  assert.doesNotMatch(hint,/script|approve|成功/)
  for(const v of [{type:'function',function:fn},{type:'tool_use',name:fn.name,input:args}]){
    assert.equal(textToolNotice(JSON.stringify(v)),hint)
  }
})

test('保留普通回答、含示例的文字、未知名称、未完成和损坏的 JSON',()=>{
  for(const text of ['好的', '例如 '+raw,raw+'\n说明',raw.slice(0,-1),raw+raw,'{bad}',raw+'!',
    '{"name":"control_video"}','{"name":"toString","arguments":{}}','{"name":"__proto__","arguments":{}}',
    '{"name":"submit_download","arguments":null}', '[]','null','<tool_call>'+raw]){
    assert.equal(textToolNotice(text),undefined)
  }
})

test('当前的全部工具在文字回复中都有可读名称',()=>{
  const tools=JSON.parse(readFileSync(new URL('../../apps/engine/src/agent/tools.json',import.meta.url)))
  assert.equal(tools.length,12)
  for(const {name} of tools)assert.match(textToolNotice(JSON.stringify({name,arguments:{}})),/没有执行「[\u4e00-\u9fff]/)
})

const request=JSON.stringify({name:'create_video',arguments:{id:'provider-choice'}})
const retry={role:'error',tool:'create_video',text:'本轮已提交相同操作或已被拒绝'}
const submitted={role:'tool',tool:'create_video',production:'approved-id',text:'已提交制作'}
const assistant={role:'assistant',text:request}

test('已提交后同轮重复创建被拦截，文字里的任务号不能覆盖实际任务',()=>{
  const messages=[{role:'user',text:'做一个视频'},submitted,retry,assistant]
  const ids=submittedProductions(messages)
  assert.deepEqual(ids,[undefined,'approved-id','approved-id','approved-id'])
  assert.equal(duplicateCreation(retry,ids[2]),true)
  assert.equal(duplicateCreation({...retry,text:'素材缺失'},ids[2]),false)
  assert.equal(duplicateCreation({...retry,tool:'control_video'},ids[2]),false)
  assert.match(textToolNotice(request,ids[3]),/本轮制作已提交。.*没有再次创建/)
  assert.doesNotMatch(textToolNotice(request,ids[3]),/provider-choice/)
  assert.match(textToolNotice(raw,ids[3]),/没有执行「查询制作进度」/)
})

test('切换到下一条用户请求时清除提交状态，拒绝、等待确认和查询结果均不可作为创建凭据',()=>{
  const messages=[submitted,{role:'user',text:'重做'},assistant,retry,
    {...submitted,role:'error'}, {...submitted,tool:'production_status'},
    {role:'tool',tool:'create_video',text:'正在处理'},assistant]
  const ids=submittedProductions(messages)
  assert.ok(ids.slice(1).every(id=>id===undefined))
  assert.equal(duplicateCreation(retry,ids[3]),false)
  assert.match(textToolNotice(request,ids.at(-1)),/没有执行「创建视频」/)
})
