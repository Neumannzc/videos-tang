import {useMemo,useState} from 'react'
import {ChevronLeft,ChevronRight} from 'lucide-react'
import {IconButton} from '../common'
import {endOf,trackOf,type Item} from '../../../../packages/studio/model'
import {cutDesk} from './cut'

function LayoutHint({i}:{i:Item}){
  const {film,report,ms,playing}=cutDesk()
  if(playing||report?.film!==film||report.at!==ms||ms<i.start||ms>=endOf(i))return null
  const region=report.regions.find(r=>'id' in r&&r.id===i.id)
  if(!region||!('axes' in region)||!region.metrics)return <small>当前帧未见文字，请检查内容和透明度。</small>
  const [x,y,a,b,c,d]=region.axes,[rows,missing,fallback]=region.metrics
  const xx=[x,x+a,x+c,x+a+c],yy=[y,y+b,y+d,y+b+d]
  const margin=Math.min(...xx,...yy,1-Math.max(...xx),1-Math.max(...yy))
  const alerts:string[]=[]
  if(missing)alerts.push('缺字 '+missing+' 个')
  if(fallback)alerts.push('部分字形使用替代字体')
  if(rows>i.text.split('\n').length)alerts.push('自动换行为 '+rows+' 行')
  if(margin<0)alerts.push('文字超出画面')
  else if(margin<.05)alerts.push('距画面边缘不足 5%')
  return <small className={'text-layout '+(alerts.length?'caution':'')} data-lines={rows} data-missing={missing}>
    {alerts.length?alerts.join(' · '):'当前帧 '+rows+' 行 · 安全边距充足'}</small>
}

export function Proofread({i}:{i:Item}){
  const {film,changeContent,pick,tool}=cutDesk()
  const [dual,mode]=useState(false)
  const subtitle=i.textRole==='subtitle'
  const lines=i.text.split('\n')
  const entries=useMemo(()=>dual?film.items.filter(v=>v.kind==='text'&&v.textRole==='subtitle'&&
    !trackOf(film,v).hidden&&!trackOf(film,v).locked).sort((a,b)=>a.start-b.start):[],[film,dual])
  const idx=entries.indexOf(i)
  const go=(n:number)=>{tool('字幕');pick(entries[n],true)}
  const update=(text:string,key:string)=>changeContent(v=>{
    v.text=text
    v.name=text.replaceAll('\n',' ').slice(0,48)||'字幕'
  },key)
  const raw=<textarea aria-label="字幕内容" className="text-editor" rows={3} maxLength={6000}
    value={i.text} onChange={e=>update(e.target.value,'text')}/>
  const enabled=subtitle&&dual
  return <section className="proofread col">
    {subtitle&&<div className="bar">
      <button className="link" aria-pressed={enabled} onClick={()=>mode(!enabled)}>{enabled?'合并编辑':'双语校对'}</button>
      {enabled&&<div className="row small-gap">
        <IconButton title="上一句" disabled={idx<=0} onClick={()=>go(idx-1)}><ChevronLeft/></IconButton>
        <small>{idx+1}/{entries.length}</small>
        <IconButton title="下一句" disabled={idx<0||idx+1>=entries.length} onClick={()=>go(idx+1)}><ChevronRight/></IconButton>
      </div>}
    </div>}
    {enabled&&lines.length<=2?<>
      {['原文','译文'].map((name,n)=><label key={name} className="col"><small>{name}</small>
        <textarea aria-label={name} rows={2} className="text-editor" value={lines[n]||''}
          maxLength={Math.max(0,5999-(lines[1-n]||'').length)}
          onChange={e=>{
            const value=e.target.value.replaceAll('\n',' ')
            const first=n?lines[0]:value,second=n?value:lines[1]
            update(second?first+'\n'+second:first,'bilingual'+n)
          }}/>
      </label>)}
      <small>两行共用当前时间，导出时保留换行。</small>
    </>:<>
      {enabled&&<small>这句已有多行，保留原文。整理成两行后即可分栏校对。</small>}
      {raw}
    </>}
    <div className="proofread-status scroll" role="status"><LayoutHint i={i}/></div>
  </section>
}
