import {SourcePlayer} from './source-player'
import {isPicture} from '../../../packages/studio/model'
import {createContext,useContext,useEffect,useEffectEvent,useState,useRef,useLayoutEffect,useImperativeHandle,type ComponentPropsWithRef,type ReactNode} from 'react'
import {AlertCircle, Check, ChevronDown, LoaderCircle, Play} from 'lucide-react'
import type {DesktopMethod,DesktopAPI,DesktopPreferences,Environment,AISettings,Preference,ChatState,LibraryState,Job,Asset,Input} from '../../../packages/core/types'
export type * from '../../../packages/core/types'
declare global {interface Window{tang:DesktopAPI}}
export const api=window.tang
export const call=api.call
export const labels={produce:'制作中心',library:'素材库',agent:'Agent 对话',download:'素材下载',editor:'视频处理',studio:'专业剪辑',projects:'工程管理',analyze:'智能分析',batch:'批量处理',tasks:'任务中心',settings:'设置'}
export type AppName=keyof typeof labels
export type SettingsTab='general'|'desktop'|'runtime'|'local'|'model'|'platform'|'storage'
export type EditPoint={film:string;revision:number;at:number;production?:string;item?:string;clip?:string;asset?:string}
export type Data={lib?:LibraryState;problem?:string;legacyFormat?:2|3|null;env:Environment;models:AISettings;logged:boolean;temporaryLogin:boolean;version:string;
  chat:ChatState&{streaming:boolean;approval?:{action?:string;draft?:boolean;category:string;links:string[];titles:string[];token:string}};prefs:Preference;suggested:string;maximized:boolean}
export type Dialog={title:string;description?:string;value?:string;accept?:string;danger?:boolean;option?:string;checked?:boolean}
export type Context={
  desktop:{options:DesktopPreferences;change:(patch:Partial<DesktopPreferences>,continuous?:boolean)=>void;flush:()=>Promise<void>}
  data:Data;lib:LibraryState;app:AppName|'';project:string;selectProject:(v:string)=>void;
  open:(name:AppName)=>void;settings:(tab?:SettingsTab)=>void;edit:(a:Asset,review?:Job)=>void;view:(asset?:Asset,kind?:Asset['kind'])=>void
  produce:(id?:string,brief?:string,ids?:string[],resume?:EditPoint)=>void;film:(id?:string,asset?:Asset,focus?:EditPoint)=>void;analyze:(id?:string,region?:{start:number;end:number})=>void;batch:(ids?:string[])=>void
  task:(job:Job)=>void;openLocal:(edit?:boolean)=>Promise<void>;toast:(v:string,bad?:boolean)=>void;
  act:<T=any>(method:DesktopMethod,args?:Input,done?:string)=>Promise<T|undefined>
  refresh:()=>Promise<void>;ask:(d:Dialog)=>Promise<string|undefined>
  workspace:(op?:string)=>Promise<void>;qr?:{qr?:string;scanned?:boolean};
}
export const Studio=createContext<Context>(null!)
export const desk=()=>useContext(Studio)
// WebKit can process a React update between listeners for the same key.
// Keep one subscription through renders and read the latest committed state.
export function useWindowKeydown(handle:(e:KeyboardEvent)=>void,capture=false){
  const onKey=useEffectEvent(handle)
  useLayoutEffect(()=>{
    window.addEventListener('keydown',onKey,capture)
    return ()=>window.removeEventListener('keydown',onKey,capture)
  },[capture])
}
export const pic=(id:string,at?:number)=>api.url?.('thumb',id,at)??('thumb/'+id+(at===undefined?'':'?at='+Math.round(at)))
export const mediaUrl=(id:string,proxy=false,image=false)=>api.url?.(image?'image':proxy?'proxy':'file',id)??((proxy?'proxy/':'file/')+id)
export const running=(j:Job)=>j.state==='running'||j.state==='queued'
export const num=(v?:number)=>!v?'0':v>=1e8?+(v/1e8).toFixed(1)+' 亿':v>=1e4?+(v/1e4).toFixed(1)+' 万':v.toLocaleString()
export function bytes(n:number){
  if(!n)return '0 B'
  const index=Math.min(4,Math.floor(Math.log(n)/Math.log(1024)))
  return +(n/1024**index).toFixed(index<=1?0:1)+' '+['B','KB','MB','GB','TB'][index]
}
const pad=(n:number)=>String(n).padStart(2,'0')
export function clock(ms:number,full=false){
  const time=Math.max(0,Math.round(ms||0)),sec=Math.floor(time/1000)
  return (sec>=3600||full?pad(Math.floor(sec/3600))+':':'')+pad(Math.floor(sec/60)%60)+':'+pad(sec%60)+(full?'.'+String(time%1000).padStart(3,'0'):'')
}
export function parseClock(text:string){
  if(!/^(\d+:){0,2}\d+([.,]\d{1,3})?$/.test(text.trim()))return NaN
  return Math.round(text.trim().replace(',','.').split(':').reduce((n,t)=>n*60+Number(t),0)*1000)
}
export const date=(v?:number|string,hour=false)=>{
  if(!v)return ''
  const d=new Date(v)
  return isNaN(+d)?String(v).slice(0,16):d.getFullYear()+'-'+pad(d.getMonth()+1)+'-'+pad(d.getDate())+(hour?' '+pad(d.getHours())+':'+pad(d.getMinutes()):'')
}
export const clamp=(n:number,min:number,max:number)=>Math.max(min,Math.min(max,n))
export const cssPercent=(x:number)=>100*x+'%'
export function usePreviousJob(id?:string){
  const {lib}=desk()
  return lib?.jobs.find(j=>j.id===id)
}
export function Spinner(){return <LoaderCircle className="spin"/>}
export function IconButton({title,children,onClick,active,disabled,css=''}:{title:string;children:ReactNode;onClick?:()=>void;active?:boolean;disabled?:boolean;css?:string}){
  return <button className={'icon-btn '+(active?'active ':'')+css} title={title} aria-label={title} disabled={disabled} onClick={onClick}>{children}</button>
}
export function Empty({icon,title,info,children}:{icon?:ReactNode;title:string;info?:ReactNode;children?:ReactNode}){
  return <div className="empty">{icon&&<div className="empty-icon">{icon}</div>}<h2>{title}</h2>{info&&<p>{info}</p>}{children}</div>
}
export function Select({value,change,children,label,disabled,css=''}:{value:string;change:(s:string)=>void;children:ReactNode;label:string;disabled?:boolean;css?:string}){
  return <label className={'select '+css}><select aria-label={label} value={value} onChange={e=>change(e.target.value)} disabled={disabled}>{children}</select><ChevronDown/></label>
}
// An intervening render can restore checked before React detects a change.
// Mouse, label and Space each activate the input with one click. Use that
// event alone, leaving the controlled field's change handler inert.
export function Checkbox({checked,change,disabled,'aria-label':label}:{checked:boolean;change:(next:boolean)=>void;disabled?:boolean;'aria-label'?:string}){
  return <input type="checkbox" aria-label={label} disabled={disabled} checked={checked} onClick={()=>change(!checked)} onChange={()=>{}}/>
}
export function Notice({children,good}:{children:ReactNode;good?:boolean}){return <div className={'notice '+(good?'good':'')} >{good?<Check/>:<AlertCircle/>}<div>{children}</div></div>}
export function Section({name,children,extra}:{name:string;children:ReactNode;extra?:ReactNode}){return <section className="section"><header><h3>{name}</h3>{extra}</header>{children}</section>}
export function ProjectPicker(){
  const {lib,project,selectProject}=desk()
  if(!lib?.projects.length)return null
  return <Select value={project} change={selectProject} label="当前项目" css="project-picker"><option value="">全部项目</option>{lib.projects.map(p=><option key={p.id} value={p.id}>{p.name}</option>)}</Select>
}
// Release native decoders and pending range requests on unmount as well as
// on source changes. React refs alone do not detach an HTML media pipeline.
export function releaseVideo(el:HTMLVideoElement){
  el.pause();el.removeAttribute('src');el.load()
}
export function Player({ref,...props}:ComponentPropsWithRef<'video'>){
  const node=useRef<HTMLVideoElement>(null)
  useImperativeHandle(ref,()=>node.current!,[])
  useLayoutEffect(()=>{
    const el=node.current!
    return ()=>releaseVideo(el)
  },[])
  return <video {...props} ref={node}/>
}
export function MediaView({asset,auto=false}:{asset:Asset;auto?:boolean}){
  const {act}=desk()
  const [failed,setFailed]=useState(false)
  const [id,setId]=useState<string>()
  const job=usePreviousJob(id)
  useEffect(()=>{if(job?.state==='done')setFailed(false)},[job?.state])
  if(isPicture(asset.file))return <img alt={asset.title} src={mediaUrl(asset.id,false,true)} onError={e=>{e.currentTarget.onerror=null;if(!e.currentTarget.src.includes('/thumb/'))e.currentTarget.src=pic(asset.id)}} style={{width:'100%',height:'100%',objectFit:'contain'}}/>
  if(failed)return <Empty icon={<Play/>} title={job&&running(job)?job.stage+' '+job.progress+'%':'当前编码无法直接预览'}
    info={job?.message||'可以在缓存中生成兼容副本，保留源文件。'}>
    {(!job||!running(job))&&<button className="btn primary" onClick={async()=>setId((await act('proxy',{id:asset.id}))?.id)}>生成兼容预览</button>}</Empty>
  if(api.native&&!auto&&!job&&asset.width>0)return <SourcePlayer key={asset.id} asset={asset} fallback={()=>setFailed(true)}/>
  return <Player key={asset.id} playsInline controls autoPlay={auto} preload="metadata" src={mediaUrl(asset.id,job?.state==='done')} onError={()=>setFailed(true)}/>
}
export function Choice({value,change,items,label}:{value:string;change:(v:string)=>void;items:[string,ReactNode][];label:string}){
  return <div className="choice" role="group" aria-label={label}>{items.map(([k,child])=><button key={k} aria-pressed={value===k} className={value===k?'selected':''} onClick={()=>change(k)}>{child}</button>)}</div>
}
export const triggerDialog=(e:React.KeyboardEvent,submit:()=>void)=>{
  if(e.key==='Enter'&&!e.nativeEvent.isComposing){e.preventDefault();submit()}
}
