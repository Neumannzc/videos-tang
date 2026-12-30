import {useEffect,useRef,useState,type ReactNode} from 'react'
import {X} from 'lucide-react'
import {desk,IconButton,Select} from '../common'
import {formatTime,limit,parseTime,round,presets,type Crop} from '../../../../packages/studio/model'

type Num={label:string;value:number;set:(v:number)=>void;min:number;max:number;step?:number;unit?:string;slide?:boolean;whole?:boolean}
export function NumberBox({label,value,set,min,max,step=1,unit,slide,whole}:Num){
  const [text,show]=useState<string>()
  const confirm=()=>{
    const v=Number(text)
    if(text?.trim()&&isFinite(v)){
      const result=limit(whole?Math.round(v):round(v),min,max)
      if(result!==value)set(result)
    }
    show(undefined)
  }
  return <div className={'m-field '+(slide?'slide':'')}><span>{label}</span>
    {slide&&<input aria-label={label+'滑块'} type="range" step={step} min={min} max={max} value={value} onChange={e=>set(+e.target.value)}/>}
    <div className="m-number"><input aria-label={label} type="number" step={step} min={min} max={max}
      value={text??String(round(value))} onChange={e=>show(e.target.value)}
      onKeyDown={e=>{if(e.key==='Enter')e.currentTarget.blur();if(e.key==='Escape')show(undefined)}} onBlur={confirm}/>
      {unit&&<small>{unit}</small>}</div></div>
}
export function TimeField({label,value,set}:{label:string;value:number;set:(v:number)=>void}){
  const [text,show]=useState<string>()
  const {toast}=desk()
  return <label className="m-field"><span>{label}</span><input className="clock-field" value={text??formatTime(value)} aria-label={label}
    onChange={e=>show(e.target.value)} onKeyDown={e=>{if(e.key==='Enter')e.currentTarget.blur();if(e.key==='Escape')show(undefined)}}
    onBlur={()=>{if(text!==undefined){const ms=parseTime(text);if(isFinite(ms)&&ms>=0&&ms<=86400000)set(ms);else toast('请输入秒数或 时:分:秒.毫秒',true)}show(undefined)}}/></label>
}
export function Pick<T extends string>({label,value,set,options}:{label:string;value:T;set:(v:T)=>void;options:Record<T,string>}){
  return <div className="m-field"><span>{label}</span><Select label={label} value={value} change={s=>set(s as T)}>{Object.entries<string>(options).map(([k,v])=><option key={k} value={k}>{v}</option>)}</Select></div>
}
export function Tick({label,value,set,disabled}:{label:string;value:boolean;set:(v:boolean)=>void;disabled?:boolean}){
  return <label className="tick row small-gap"><input type="checkbox" checked={value} disabled={disabled} onChange={e=>set(e.target.checked)}/>{label}</label>
}
export function Color({label,value,set}:{label:string;value:string;set:(v:string)=>void}){
  return <label className="m-field"><span>{label}</span><span className="row small-gap"><small>{value}</small>
    <input type="color" value={value} aria-label={label} onChange={e=>set(e.target.value)}/></span></label>
}
export function Sizes({width,height,fps,set,auto=false}:{width:number;height:number;fps:number;auto?:boolean;set:(v:{width?:number;height?:number;fps?:number})=>void}){
  const choose=presets.findIndex(row=>row[1]===width&&row[2]===height)
  const [selected,select]=useState(-1)
  const match=presets[selected]?.[1]===width&&presets[selected]?.[2]===height?selected:choose
  const even=(n:number)=>n===0&&auto?0:limit(Math.round(n/2)*2,64,7680)
  return <>
    <div className="m-field"><span>比例预设</span><Select label="比例预设" value={String(match)} change={v=>{
      const p=presets[+v];select(+v);if(p)set({width:p[1],height:p[2]});else if(auto)set({width:0,height:0})
    }}>
      <option value="-1">{auto&&!width&&!height?'跟随素材':'自定义'}</option>
      {presets.map(([name,w,h],k)=><option value={k} key={name}>{name} · {w}×{h}</option>)}
    </Select></div>
    <div className="m-two"><NumberBox label="宽" value={width} min={auto?0:64} max={7680} step={2} set={n=>set({width:even(n)})}/>
      <NumberBox label="高" value={height} min={auto?0:64} max={7680} step={2} set={n=>set({height:even(n)})}/></div>
    <NumberBox label="帧率" min={auto?0:1} max={120} step={.001} unit="fps" value={fps} set={n=>set({fps:n})}/>
  </>
}
export function CropBox({value,set}:{value:Crop;set:(v:Crop)=>void}){
  return <div className="m-two">{([['top','上','bottom'],['bottom','下','top'],['left','左','right'],['right','右','left']] as const).map(([key,label,other])=>
    <NumberBox label={label} key={key} unit="%" value={value[key]} min={0} max={Math.max(0,99-value[other])} set={n=>set({...value,[key]:n})}/>)}</div>
}
export function Box({title,children}:{title:string;children:ReactNode}){
  return <div className="m-group"><h4>{title}</h4>{children}</div>
}
export function Layer({children,title,close,css=''}:{children:ReactNode;title:string;close:()=>void;css?:string}){
  const ref=useRef<HTMLDivElement>(null)
  useEffect(()=>{
    const handle=(e:KeyboardEvent)=>{
      if(e.key==='Escape'&&!document.querySelector('.desktop>.shade')&&ref.current?.closest('.frame.focused'))close()
    }
    window.addEventListener('keydown',handle)
    return ()=>window.removeEventListener('keydown',handle)
  },[close])
  return <div ref={ref} className="shade m-layer" onPointerDown={e=>{if(e.currentTarget===e.target)close()}}>
    <div role="dialog" aria-label={title} className={'modal m-dialog '+css}>
      <div className="bar"><h2>{title}</h2><IconButton title="关闭对话框" onClick={close}><X/></IconButton></div>
      {children}
    </div>
  </div>
}
export function useShelf<T>(name:string){
  const {toast}=desk()
  const key='tang.studio.'+name
  const [values,update]=useState<{name:string;value:T}[]>(()=>{
    try{return JSON.parse(localStorage.getItem(key)||'[]')}catch{return []}
  })
  function put(name:string,value?:T){
    const next=values.filter(v=>v.name!==name)
    if(value)next.unshift({name,value})
    try{localStorage.setItem(key,JSON.stringify(next.slice(0,32)));update(next.slice(0,32));return true}
    catch{toast('无法保存预设，请检查本地存储空间。',true);return false}
  }
  return {values,put}
}
