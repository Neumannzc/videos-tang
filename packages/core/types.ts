export type Mode = 'original'|'repair'|'crop'
export type Rect = [number,number,number,number]
export type QuickCut={eligible:boolean;copied?:boolean;reason?:string;frames?:number;start:number;end:number;previousKey?:number;previousEndKey?:number;audioTailMs?:number}
export type Clip = {quickCut?:QuickCut,source:string, start:number, end:number, mode:Mode, boxes:Rect[], sourceHash:string}
export type MediaInfo = {duration:number,width:number,height:number,audio:boolean,codec:string,fps:number,variable?:boolean,frameRate?:string,timeBase?:string,frames?:number,frameOrigin?:number}
export interface Comment {name:string,text:string,likes?:number,date?:string}
export interface Candidate {
  title:string; author?:string; views?:number; likes?:number; description?:string; published?:string; url:string
  bvid:string; page:number; seconds?:number; local?:string; comments?:Comment[]; durationText?:string
}
export type Asset = MediaInfo & {
  id:string; kind:'raw'|'clip'; file:string; title:string; topic:string; sub:string; size:number
  created:number; stamp:number; favorite:boolean; sha:string; origin?:string; site:string; url?:string
  page?:number; bvid?:string; published?:string; author?:string; views?:number; likes?:number
  comments?:Comment[]; note?:string; description?:string; clip?:Clip; missing?:boolean; trashed?:number; hashMismatch?:boolean
}
export interface Project {id:string; name:string; assets:string[]; count?:number}
export type JobKind = 'download'|'export'|'compare'|'proxy'|'import'|'backup'|'scan'|'migration'|'render'|'analysis'|'batch'|'pack'|'unpack'|'record'
export interface Job {
  id:string; batch:string; name:string; kind:JobKind; state:'queued'|'running'|'done'|'existing'|'error'|'cancelled'|'interrupted'
  stage:string; progress:number; created:number; workflow?:string; session?:string; project?:string; asset?:string; film?:string; path?:string
  proxyAligned?:boolean; proxySource?:string
  message?:string; quickCut?:QuickCut; url?:string; variants?:Partial<Record<Mode,string>>; ready?:boolean; resume?:EditRequest
}
export interface LibraryState {
  next?:Input; jobsTruncated?:boolean
  token:string; delta?:{from:string;removed:string[];changed:{index:number;asset:Asset}[]}
  workspace:string; assets:Asset[]; projects:Project[]; jobs:Job[]; legacy:number; free:number; cache:number
  version:string; id:string; issues:string[]; totals:{all?:number;raw:number,clip:number,size:number,trash:number}
}
export type Source='cn'|'official'|'offline'
export type Theme='system'|'light'|'dark'
export type Part='python'|'media'|'base'|'bili'
export type Health={bytes?:number;packed?:boolean;part:Part|'engine'|'node'|'pi'|'disk';name:string;state:'ok'|'off'|'error';info:string;path?:string;version?:string}
export type Environment = {local?:{vision?:string;voice?:string};notice?:string;health:Health[]; source:Source; bili:boolean; kitSize:number; external?:string; previous:boolean; location:string; busy?:string}
export type CandidateQuery={kind:'keyword'|'author'|'hot'|'rank'|'detail';query?:string;order?:'latest'|'views'|'relevance';days?:number;limit?:number;page?:number}
export type DownloadRequest={links:string[];category?:string;height?:number;folder?:string;project?:string;session?:string}
export type EditRequest={quickCut?:boolean;source:string;start:number;end:number;mode:Mode;boxes:Rect[];title:string;category:string;sub?:string;project?:string;review?:string}
export type ModelOverrides={context?:number;output?:number;effort?:string}
export type ModelParameters={
  context?:number;output?:number;reasoning?:boolean;efforts?:string[];defaultEffort?:string
  sources?:Partial<Record<'context'|'output'|'efforts'|'reasoning','wenpai'|'docs'|'snapshot'>>
  manual?:ModelOverrides
}
export type ModelCatalog=Record<string,ModelParameters>
export type Provider={parameters?:ModelCatalog;id:string; label:string; baseUrl:string; api:'anthropic-messages'|'openai-completions';models:string[];selected:string;hasKey?:boolean;temporary?:boolean}
export type ProviderPreset=Pick<Provider,'id'|'label'|'api'|'baseUrl'> & {group:string;aliases?:string;keys?:string;builtin?:boolean;models?:string[]}
export type AISettings={presets?:ProviderPreset[];problem?:string;backup?:string;profiles:Provider[];active:string;secure:boolean;available:boolean}
export type ShotResult={asset:string;title:string;label:string;start:number;end:number}
export type ChatItem={hits?:ShotResult[];role:'assistant'|'user'|'tool'|'error';text:string;results?:Candidate[];jobs?:string[];film?:string;production?:string;tool?:string}
export type Session={archivedSource?:boolean;id:string;title:string;updated:number;workspace:string;profile:string;model:string}
export type ChatState={damaged?:number;current?:string;busy:boolean;history:Session[];messages:ChatItem[];pending:string[]}
export type DesktopPreferences={
  shortcuts:boolean;desktopComposer:boolean;wallpaperClick:boolean;titleBarAction:'fill'|'minimize'|'none'
  dockSize:number;dockMagnification:number;dockPosition:'left'|'bottom'|'right'
  dockAutoHide:boolean;dockIndicators:boolean;dockOrder:string[]
}
export type Preference=Partial<DesktopPreferences>&{theme:Theme; workspace?:string; workspaceId?:string; category:string; sub:string; confirmAI:boolean; lastProject?:string;warmAgent?:boolean}
export type EventMessage={event:string;data?:any}
export type Notify = (event:string,data?:unknown)=>void
export type Paths = {data:string;cache:string;resources:string;workspace:string;version:string;expectedId?:string}
export type Input=Record<string,any>
export type {DesktopMethod} from './native-contracts'
export type DesktopAPI={
  native?:boolean
  nativePreview?:boolean
  monitor?:(args:Input)=>Promise<{at:number;level:number}|null>
  url?:(kind:string,id:string,at?:number)=>string
  call:<T=any>(method:import('./native-contracts').DesktopMethod,args?:Input)=>Promise<T>
  listen:(cb:(message:EventMessage)=>void)=>()=>void
}
