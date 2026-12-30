import type {ToolName} from '../../../packages/core/native-contracts'
import type {ChatItem} from '../../../packages/core/types'

const labels:Record<ToolName,string>={
  create_video:'创建视频',analyze_assets:'分析素材',production_status:'查询制作进度',
  control_video:'控制制作任务',edit_video:'修改镜头',bili_search:'搜索 B 站',
  library_search:'搜索素材库',semantic_search:'查找镜头',create_rough_cut:'创建粗剪工程',
  submit_download:'提交下载',task_status:'查询任务状态',cancel_batch:'取消批次'
}

function object(v:unknown):v is Record<string,unknown>{
  return !!v&&typeof v==='object'&&!Array.isArray(v)
}

// Only a successful creation event in the same user turn can supply this ID.
// Do not infer success from a provider's text, a status lookup or a pending approval.
export function submittedProductions(messages:readonly ChatItem[]){
  let submitted:string|undefined
  return messages.map(m=>{
    if(m.role==='user')submitted=undefined
    else if(m.role==='tool'&&m.tool==='create_video'&&m.production)submitted=m.production
    return submitted
  })
}

export function duplicateCreation(m:ChatItem,submitted?:string){
  return !!submitted&&m.role==='error'&&m.tool==='create_video'&&m.text==='本轮已提交相同操作或已被拒绝'
}

// Display only. A text message must never become a command, even with valid arguments.
export function textToolNotice(raw:string,submitted?:string):string|undefined{
  let s=raw.trim()
  const fenced=/^(```|~~~)(?:json)?[ \t]*\r?\n([\s\S]*)\r?\n\1$/i.exec(s)
  if(fenced)s=fenced[2].trim()
  if(s.startsWith('<tool_call>')&&s.endsWith('</tool_call>'))s=s.slice(11,-12).trim()
  if(!s.startsWith('{')||!s.endsWith('}'))return
  let value:unknown
  try{value=JSON.parse(s)}catch{return}
  if(!object(value))return
  const call=value.type==='function'?value.function:value
  if(!object(call)||typeof call.name!=='string'||!Object.hasOwn(labels,call.name))return
  const args=call.type==='tool_use'?call.input:call.arguments
  if(!object(args)&&typeof args!=='string')return
  const name=call.name as ToolName
  if(name==='create_video'&&submitted)return '本轮制作已提交。这条文字没有再次创建任务。'
  const hint=name==='production_status'?'可在制作中心查看进度。':''
  return '这条消息是普通文字，没有执行「'+labels[name]+'」。'+hint
}
