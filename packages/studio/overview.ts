import type {Detail} from '../workflow/model'
import type {Film} from './model'

export type Pin={kind:'caption'|'replace'|'issue'|'agent'|'mark';at:number;end:number;label:string;item?:string;clip?:string;asset?:string}
export const pinLabels={caption:'待核字幕',replace:'换镜',issue:'质检',agent:'Agent 选镜',mark:'标记'}

export function overviewPins(f:Film,revision:number,detail?:Detail):Pin[]{
  const pins:Pin[]=f.markers.map(m=>({kind:'mark',at:m.at,end:m.at,label:m.name}))
  if(!detail||!revision||detail.film!==f.id||detail.revision!==revision||detail.currentRevision!==revision)return pins
  const items=new Map(f.items.map(i=>[i.id,i]))
  const shots=new Map(detail.decisions.map(d=>[d.clip,d]))
  for(const d of detail.decisions){
    const i=items.get(d.clip)
    if(!i||!d.length||d.start!==i.start||d.length!==i.length||d.chosen.asset!==i.asset)continue
    const section={at:d.start,end:d.start+d.length,clip:d.clip,item:d.clip,asset:i.asset}
    if(d.replaced||d.reason?.startsWith('审片后替换'))pins.push({...section,kind:'replace',label:d.chosen.title})
    if(detail.session&&d.agentSelection)pins.push({...section,kind:'agent',label:d.reason||d.chosen.title})
  }
  if(detail.state==='review'){
    for(const cue of detail.captionChecks||[]){
      if(cue.checked||!items.has(cue.id)||!shots.has(cue.clip))continue
      pins.push({kind:'caption',at:cue.start,end:cue.end,label:cue.text,item:cue.id,clip:cue.clip,asset:shots.get(cue.clip)?.chosen.asset})
    }
    if(detail.preview?.revision===revision)for(const issue of detail.preview.quality?.issues||[]){
      if(!Number.isFinite(issue.start)||detail.expectedIssues?.includes(issue.id))continue
      const item=issue.clip&&items.has(issue.clip)?issue.clip:undefined
      const clip=item&&shots.has(item)?item:undefined
      pins.push({kind:'issue',at:issue.start,end:issue.end??issue.start,label:issue.message,item,clip,asset:clip?shots.get(clip)?.chosen.asset:undefined})
    }
  }
  return pins.sort((p,q)=>p.at-q.at)
}
