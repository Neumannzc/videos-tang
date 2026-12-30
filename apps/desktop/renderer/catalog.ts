import {call,type Asset,type Input,type LibraryState} from './common'

type Page={assets?:Asset[];links?:[string,string][];next?:Input;reset?:boolean}

// Incomplete lists are for initial browsing only. Build subsequent pages
// off-screen, then publish the assets and all memberships together.
export async function readCatalog(first:LibraryState,cancelled:()=>boolean){
  const assets=first.assets.slice()
  const projects=first.projects.map(p=>({...p,assets:[...p.assets]}))
  const byId=new Map(projects.map(p=>[p.id,p]))
  let cursor=first.next
  while(cursor&&!cancelled()){
    const page:Page=await call('catalog.page',cursor)
    if(page.reset||cancelled())return
    if(page.assets)assets.push(...page.assets)
    for(const [project,asset] of page.links||[])byId.get(project)?.assets.push(asset)
    cursor=page.next
  }
  if(cancelled())return
  if(first.totals.all!==undefined&&assets.length!==first.totals.all||
    projects.some(p=>p.count!==undefined&&p.assets.length!==p.count))throw new Error('数量不一致，请重新加载素材库。')
  return {assets,projects,next:undefined}
}
