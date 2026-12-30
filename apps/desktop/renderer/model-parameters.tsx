import {useState} from 'react'
import {ChevronDown,SlidersHorizontal} from 'lucide-react'
import {Select,type ModelCatalog,type ModelOverrides,type ModelParameters} from './common'

const levels:Record<string,string>={none:'关闭',minimal:'极低',low:'低',medium:'中',high:'高',xhigh:'极高',max:'最大'}
const sources={wenpai:'文派数聚',docs:'服务商文档',snapshot:'内置目录快照'}
const priority={snapshot:0,wenpai:1,docs:2}
const readable=(n?:number)=>n?.toLocaleString('en-US')
type Field='context'|'output'|'efforts'|'reasoning'
function source(info:ModelParameters,key:Field){
  const label=info.sources?.[key]
  return label?sources[label]:info[key]!==undefined?'服务商接口':'未提供'
}

export function mergeParameters(previous:ModelCatalog,incoming:ModelCatalog){
  const updated={...previous}
  for(const [id,item] of Object.entries(incoming)){
    const prior=previous[id]||{}
    const merged={...prior,...item,manual:prior.manual,sources:{...prior.sources}}
    for(const key of ['context','output','reasoning','efforts'] as const){
      if(item[key]===undefined)continue
      const before=prior.sources?.[key],after=item.sources?.[key]
      // A network failure should not downgrade saved first-party or live catalog values.
      if(prior[key]!==undefined&&after&&(!before||priority[before]>priority[after])){
        Object.assign(merged,{[key]:prior[key]})
        if(key==='efforts')merged.defaultEffort=prior.defaultEffort
      }else{
        merged.sources[key]=item.sources?.[key]
        if(key==='efforts')merged.defaultEffort=item.defaultEffort
      }
    }
    if(merged.reasoning===false){delete merged.efforts;delete merged.defaultEffort}
    Object.defineProperty(updated,id,{value:merged,writable:true,configurable:true,enumerable:true})
  }
  return updated
}

export function ModelOptions({models,selected,parameters,disabled,change}:{
  models:string[];selected:string;parameters:ModelCatalog;disabled:boolean;change:(id:string,v:ModelOverrides)=>void
}){
  const [open,expand]=useState(false)
  const [focus,choose]=useState(selected)
  const id=open&&models.includes(focus)?focus:selected
  const info:ModelParameters=parameters[id]||{}
  const manual=info.manual||{}
  const context=manual.context??info.context,output=manual.output??info.output
  const effort=manual.effort||info.defaultEffort
  const summary=[context&&('上下文 '+readable(context)),output&&('输出 '+readable(output)),effort&&('思考 '+levels[effort])].filter(Boolean).join(' · ')
  const customized=Object.values(manual).some(v=>v!==undefined)
  const numeric=(key:'context'|'output',label:string)=><label className="field grow">
    {label}
    <input aria-label={label} type="number" min="1" step="1" max={info.sources?.[key]?100000000:info[key]||100000000}
      disabled={disabled} placeholder={info[key]?String(info[key]):'自动 · 可选填'} value={manual[key]??''}
      onChange={e=>change(id,{...manual,[key]:e.target.value===''?undefined:Number(e.target.value)})}/>
    <small>{source(info,key)} {readable(info[key])}</small>
  </label>
  return <div className="model-options">
    <button className="bar" aria-expanded={open} aria-label="模型参数" onClick={()=>{choose(selected);expand(!open)}}>
      <SlidersHorizontal/>模型参数
      <small className="ellipsis grow">{open?id:summary||'自动 · 获取列表时识别'}</small><ChevronDown/>
    </button>
    {open&&<div className="stack">
      <div className="row">
        {models.length>1&&<Select label="配置模型参数" css="grow" value={id} change={choose}>
          {models.map(m=><option key={m} value={m}>{m}{m===selected?' · 默认':''}</option>)}
        </Select>}
        <button className="link spacer" disabled={!customized||disabled} onClick={()=>change(id,{})}>恢复自动</button>
      </div>
      <div className="row wrap start">
        {numeric('context','上下文窗口')}
        {numeric('output','最大输出')}
        <div className="field grow">思考强度
          <Select label="思考强度" value={manual.effort||''} disabled={disabled||info.reasoning===false&&!manual.effort}
            change={effort=>change(id,{...manual,effort:effort||undefined})}>
            <option value="">{info.reasoning===false?'不支持思考':info.defaultEffort?'自动 · '+levels[info.defaultEffort]:'服务商默认'}</option>
            {(info.efforts||Object.keys(levels)).map(level=><option key={level} value={level}>{levels[level]} ({level})</option>)}
          </Select>
          <small>{info.efforts?source(info,'efforts'):info.reasoning===false?source(info,'reasoning'):'未公布档位，建议自动'}</small>
        </div>
      </div>
      <p>窗口和输出以 Token 为单位。留空时自动使用识别值，实际输出还受剩余上下文限制。</p>
    </div>}
  </div>
}
