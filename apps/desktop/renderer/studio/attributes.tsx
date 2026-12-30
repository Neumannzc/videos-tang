import {useMemo,useState} from 'react'
import {Copy,Trash2} from 'lucide-react'
import {desk,IconButton,Select} from '../common'
import {Pick,useShelf} from './fields'
import {cutDesk} from './cut'
import {captureAttributes,attributeTargets,applyAttributes,groupedStyle,type Group,type Scope} from '../../../../packages/studio/attributes'
import {textRole,type Item} from '../../../../packages/studio/model'

const families={sans:'Noto Sans CJK SC',serif:'Noto Serif CJK SC',wen:'WenQuanYi Micro Hei',mono:'DejaVu Sans Mono'}
const labels:Record<Group,string>={font:'字体与对齐',paint:'颜色与描边',position:'包含位置',grade:'调色'}
const textGroups:Group[]=['font','paint','position']
const visualGroups:Group[]=['grade']

export function AttributesPanel({i}:{i:Item}){
  const {film:f,change,sel,copied,setCopied}=cutDesk()
  const {ask,toast}=desk()
  const own=captureAttributes(f,i)
  const shelf=useShelf<typeof own>('styles.'+(own.kind==='text'?own.role:'visual'))
  const presets=shelf.values
  const [from,choose]=useState('')
  const [scope,setScope]=useState<Scope>('current')
  const [legacy,include]=useState(false)
  const [groups,check]=useState<Group[]>(own.kind==='text'?['font','paint']:['grade'])
  const compatible=copied&&(copied.kind==='text'?i.kind==='text'&&copied.role===textRole(i):i.kind!=='text')
  const preset=presets.find(p=>'preset:'+p.name===from)
  const a=from==='copy'&&compatible?copied!:preset?.value||own
  const subtitle=own.kind==='text'&&own.role==='subtitle'
  const sample=a.kind==='text'?groupedStyle(i.style,a.style,groups):undefined
  const targets=useMemo(()=>attributeTargets(f,i,sel,scope,a,legacy),[f,i,sel,scope,a.kind,legacy])
  const inferred=useMemo(()=>scope!=='current'&&own.kind==='text'?
    attributeTargets(f,i,sel,scope,a,true).filter(v=>!v.textRole):[],[f,i,sel,scope,a.kind])
  const count=targets.filter(v=>a!==own||v!==i).length
  const save=async()=>{
    const name=await ask({title:'保存属性预设',value:preset?.name||(subtitle?'字幕样式':own.kind==='visual'?'画面调色':'文字样式'),accept:'保存'})
    if(!name?.trim())return
    if(presets.some(p=>p.name===name)&&!await ask({title:'覆盖同名预设？',description:name,accept:'覆盖'}))return
    if(shelf.put(name,own)){choose('preset:'+name);toast('已保存预设，可跨工程使用')}
  }
  const apply=()=>{
    if(!groups.length||!count)return
    if(change(next=>applyAttributes(next,i.id,sel,scope,a,groups,legacy))){
      toast('已应用到 '+count+' 个片段')
      setScope('current');choose('');include(false)
    }
  }
  const description=subtitle?['当前句','选中字幕','同轨字幕']:['当前片段','同类选中项','同轨同类']
  return <div className="m-group style-scope">
    <div className="bar"><h4>应用属性</h4><div className="row small-gap">
      <button className="link" onClick={()=>{setCopied(own);choose('');toast('已复制属性，请选中目标后从来源中选择已复制属性')}}><Copy/>复制属性</button>
      <button className="link" onClick={save}>存预设</button></div></div>
    <div className="m-field"><span>来源</span><Select label="属性来源" value={from} change={choose}>
      <option value="">当前片段</option>
      {compatible&&<option value="copy">已复制属性</option>}
      {presets.map(p=><option value={'preset:'+p.name} key={p.name}>{p.name}</option>)}
    </Select>{preset&&<IconButton title="删除属性预设" onClick={async()=>{
      if(await ask({title:'删除属性预设？',description:preset.name,accept:'删除',danger:true})){
        shelf.put(preset.name);choose('')
      }
    }}><Trash2/></IconButton>}</div>
    <Pick label="应用范围" value={scope} options={{current:description[0],selected:description[1],track:description[2]}}
      set={v=>{setScope(v);include(false)}}/>
    {from&&a!==own&&<>
      {sample&&a.kind==='text'&&<>
        <div className="attr-sample" style={{fontFamily:families[sample.font],color:sample.color,
          fontWeight:sample.bold?700:400,fontStyle:sample.italic?'italic':'normal',textAlign:sample.align,
          textShadow:sample.shadow?'1px 2px 3px #0009':undefined,
          backgroundColor:sample.box?sample.background+Math.round(sample.box*2.55).toString(16).padStart(2,'0'):undefined}}>{i.text||'样式预览 Aa'}</div>
        <small>字号 {sample.size}% · {groups.includes('position')?'位置 '+a.x+'% / '+a.y+'%':'保留目标位置'}</small>
      </>}
      {a.kind==='visual'&&<small>亮度 {a.grade.light} · 对比度 {a.grade.contrast} · 饱和度 {a.grade.saturation}%</small>}
      <small>来源 {a.width} × {a.height}{(a.width!==f.width||a.height!==f.height)?'，画幅已变，按相对比例应用。':''}
        {a.kind==='text'&&' 缺少字体时使用系统替代字体。'}</small>
    </>}
    {(scope!=='current'||from)&&<>
      <div className="row wrap small-gap">{(a.kind==='text'?textGroups:visualGroups).map(g=>
        <label className="tick row small-gap" key={g}><input aria-label={labels[g]} type="checkbox" checked={groups.includes(g)}
          onChange={e=>check(e.target.checked?[...groups,g]:groups.filter(k=>k!==g))}/>{labels[g]}</label>)}</div>
      {inferred.length>0&&<details><summary>未标用途的旧文字 · {inferred.length} 条</summary>
        <div className="attr-legacy scroll">{inferred.map(v=><p key={v.id}>{v.text||'空文字'}</p>)}</div>
        <label className="tick row small-gap"><input type="checkbox" checked={legacy} onChange={e=>include(e.target.checked)}/>包含以上旧文字</label></details>}
      {legacy&&<small>已包含 {inferred.length} 条未标用途的旧文字</small>}
      {groups.includes('position')&&targets.some(v=>v.keys.length>0)&&<small>已有位置关键帧会整体平移。</small>}
      <button className="btn small apply-attributes" disabled={!count||!groups.length} onClick={apply}>应用到 {groups.length?count:0} 个{subtitle?'字幕片段':'片段'}</button>
    </>}
    {scope==='current'&&!from&&<small>直接修改仅影响{description[0]}。选择范围后可批量应用。</small>}
  </div>
}
