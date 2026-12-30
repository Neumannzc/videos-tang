import type {Job,MediaInfo} from '../core/types'
import type {Brief,Hit,RenderSettings} from '../studio/model'

export type ProductionSpec=Omit<Brief,'chosen'|'captions'>&{
  preference?:'balanced'|'quality'|'long'
  firstAsset?:string;requiredIds?:string[];requiredLinks?:string[];mustUseAll?:boolean;language?:string
  project?:string;ids:string[];links:string[];maxDownloads:number;vision:boolean;captions:boolean;threshold:number;minQuality:number
  avoidUsed:boolean;exclude:string[];allowShort:boolean;delivery:'review'|'export';resolution:540|720|1080|2160;device:RenderSettings['device']
}
export type CreateVideo=Partial<ProductionSpec>&{localLimit?:number}
export type State='queued'|'running'|'pausing'|'paused'|'interrupted'|'review'|'done'|'failed'|'cancelled'
export type Phase='collect'|'analyze'|'select'|'draft'|'preview'|'review'|'export'|'verify'|'done'
export const phases:Record<Phase,string>={
  collect:'收集素材',analyze:'分析素材',select:'挑选镜头',draft:'编排时间线',preview:'生成审片',review:'等待确认',
  export:'合成成片',verify:'核验文件',done:'已交付'
}
export const states:Record<State,string>={
  queued:'排队中',running:'制作中',pausing:'正在停止',paused:'已暂停',interrupted:'上次中断',review:'待审片',done:'已交付',failed:'需处理',cancelled:'已取消'
}
export type Step={attempts:number;job?:string;state?:Job['state'];message?:string;reused?:boolean}
export type Source={
  kind:'local'|'link'|'fill';reusedLocal?:boolean;link?:string;query?:string;asset?:string;title?:string;sha?:string;download?:Step;analysis:Step
}
export type Choice=Pick<Hit,'asset'|'title'|'label'|'start'|'end'|'score'|'quality'|'semantic'|'exact'>&{id:string;evidence?:string;usedIn?:string[];useCount?:number;reuseKey?:string}
export type Decision={
  feedback?:'keep'|'reject'
  sourceOut?:number;reverse?:boolean;freeze?:boolean;speed?:number;endSpeed?:number;reused?:boolean
  agentSelection?:boolean;replaced?:boolean
  reason?:string;rejected?:{shot:string;reason:string}[];captionReview?:string[]
  clip:string;query:string;start:number;length:number;offset:number;locked:boolean;chosen:Choice;alternatives:Choice[]
}
export type Issue={code:string;level:'error'|'warning'|'info';start:number;end?:number;message:string;clip?:string;asset?:string}
export type Quality={legacyRefresh?:boolean;measured:boolean;audio:boolean;issues:(Issue&{id:string;detail?:string})[];truncated:boolean}
export type Cut=Pick<Decision,'clip'|'start'|'length'|'offset'|'sourceOut'|'reverse'|'freeze'|'query'>&{title:string;asset:string}
export type Comparison={versions:{revision:number;id:string}[];revision:number;id:string;available:boolean;duration:number;
  changes?:{kind:'added'|'removed'|'changed';before?:Cut;after?:Cut}[]}
export type Artifact={
  quality?:Quality
  visibility?:{issues:Issue[];firstPictureFrame?:number;firstByAsset:Record<string,number>}
  id:string;kind:'preview'|'export';film:string;revision:number;relative:string;manifest?:string;hash:string;bytes:number
  stats?:{firstVisibleFrames?:Record<string,number>;segments:number;hits:number;audioHits:number;reuse?:boolean;videoHit?:boolean;reuseFallback?:string};verified?:boolean
  media:MediaInfo;encoder:string;engine:string;created:number
}
export type Production={
  expectedIssues?:string[]
  captionChecks?:{id:string;clip:string;start:number;end:number;text:string;checked:boolean}[]
  captionReview?:string[];shortfallMs?:number
  schema:1;id:string;session?:string;created:number;updated:number;spec:ProductionSpec;state:State;phase:Phase;progress:number
  sources:Source[];notes:string[];error?:string;gaps:string[];decisions:Decision[];film?:string;revision?:number;digest?:string
  pendingFilm?:{id:string;digest:string};duration?:number;preview?:Artifact;output?:Artifact;approved?:number
  previewStep:Step;exportStep:Step;attempts:number;changes:string[]
}
export type Summary=Pick<Production,'id'|'state'|'phase'|'progress'|'created'|'updated'|'film'|'revision'|'duration'|'error'|'attempts'>&{
  name:string;count:number;ready:number;failed:number;target:number;ratio:string;previewId?:string;outputId?:string
}
export type Detail=Production&{currentRevision?:number;active:Job[];previewPath?:string;outputPath?:string;manifestPath?:string}
export type ControlVideo={id:string;action:'pause'|'resume'|'retry'|'cancel'|'approve'|'refresh'|'supplement'|'accept_short';revision?:number;ids?:string[];reuse?:boolean}
export type EditVideo={id:string;revision:number;clip:string;action:'replace'|'lock'|'unlock'|'check_caption'|'uncheck_caption'|'feedback'|'expect'|'unexpect';vote?:'keep'|'reject'|'clear';issue?:string;shot?:string;offset?:number;caption?:string;reuseKey?:string}
export const activeState=(state:State)=>['queued','running','pausing'].includes(state)
export const succeeded=(s?:Step)=>s?.state==='done'||s?.state==='existing'
export function summarize(p:Production):Summary{
  const {id,state,phase,progress,created,updated,film,revision,duration,error,attempts,spec}=p
  return {id,state,phase,progress,created,updated,film,revision,duration,error,attempts,name:spec.name,target:spec.seconds*1000,
    ratio:spec.ratio,count:p.sources.length,ready:p.sources.filter(s=>succeeded(s.analysis)).length,
    failed:p.sources.filter(s=>s.analysis.state==='error'||s.download?.state==='error').length,
    previewId:p.preview?.id,outputId:p.output?.id}
}
