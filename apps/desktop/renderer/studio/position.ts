import {endOf,total,type Film} from '../../../../packages/studio/model'
import type {EditPoint} from '../common'

// Per workspace, per project. Never write a cursor into the document or
// create an undo entry. A saved cursor is valid for exactly one revision.
const key=(space:string,film:string)=>'tang.position.'+space+'.'+film
export function rememberPosition(space:string,f:Film,revision:number,ms:number,selected?:string){
  const at=Math.min(total(f),ms)
  const item=f.items.find(i=>selected===i.id&&i.start<=at&&endOf(i)>at)?.id
  try{localStorage.setItem(key(space,f.id),JSON.stringify({film:f.id,at,revision,item}))}catch{}
}
export function lastPosition(space:string,f:Film){
  try{
    const point:EditPoint=JSON.parse(localStorage.getItem(key(space,f.id))||'null')
    if(!point||point.film!==f.id)return
    if(point.revision!==f.revision||!Number.isSafeInteger(point.at)||point.at<0||point.at>total(f)||
      point.item&&!f.items.some(i=>i.id===point.item))return 'stale'
    const {at,revision,item}=point
    return {film:f.id,at,revision,item}
  }catch{}
}
