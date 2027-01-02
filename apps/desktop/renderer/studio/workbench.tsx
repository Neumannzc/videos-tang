import {useRef,useState} from 'react'
import {ArrowUpFromLine,FilePlus2,Files,Folders,History,Keyboard,PenLine,Redo2,Save,Undo2} from 'lucide-react'
import {desk,useWindowKeydown,Empty,IconButton,Spinner} from '../common'
import {atFrame,endOf,frameMS,limit,type Film} from '../../../../packages/studio/model'
import {Cut,cutDesk,useCut,type Start} from './cut'
import {Bin} from './bin'
import {Monitor} from './monitor'
import {Inspector} from './inspector'
import {Tracks} from './tracks'
import {Output} from './output'
import {CreateFilm,Versions} from './projects'
import {Layer} from './fields'

import {Voice} from './voice'

function Session(){
  const c=cutDesk()
  const {film:f,save,stamp,undo,seek,ms,play,playing,length,canUndo,canRedo,items,view,setView}=c
  const {app,ask,openLocal,toast}=desk()
  const [dialog,modal]=useState<'new'|'record'|'history'|'keys'|{film:Film;selection?:[number,number]}>()
  const root=useRef<HTMLDivElement>(null)
  const [position,ratio]=useState(58)
  const close=()=>modal(undefined)
  const rename=async()=>{
    const name=await ask({title:'修改工程名称',value:f.name,accept:'修改'})
    if(!name||name===f.name)return
    if(/[\\/:*?"<>|\x00-\x1f]/.test(name)||name.startsWith('.')||name.endsWith('.')||new TextEncoder().encode(name).length>208||name.length>80)
      return toast('工程名称含有特殊字符或过长。',true)
    c.change(next=>next.name=name.normalize('NFC'))
  }
  const record=()=>{
    play(false)
    // The bin player and segment preview can play independently of the rail.
    root.current?.querySelectorAll<HTMLMediaElement>('video,audio').forEach(v=>v.pause())
    modal('record')
  }
  const openOutput=async()=>{
    play(false)
    const film=await c.forExport()
    if(film)modal(current=>current??{film,selection:items.length?[Math.min(...items.map(i=>i.start)),Math.max(...items.map(endOf))]:undefined})
  }
  const versions=async()=>{if(await save())modal('history')}
  useWindowKeydown(e=>{
    if(app!=='studio'||dialog||c.opening)return
    const target=e.target as Element
    if(document.querySelector('.window-switcher')||target?.closest?.('[data-item=desktop],.menu-zone,.desktop-pop,.dock'))return
    if(e.defaultPrevented||e.isComposing||e.keyCode===229||e.altKey||document.querySelector('.desktop>.shade,.focused [role=dialog]')||target?.closest?.('input:not([type=range]):not([type=checkbox]),select,textarea,[contenteditable=true]'))return
    if(e.key===' '&&target?.closest?.('input[type=checkbox],button,summary'))return
    if(e.key==='Escape'&&c.cancelGesture.current){e.preventDefault();e.stopImmediatePropagation();c.cancelGesture.current();return}
    const mod=e.ctrlKey||e.metaKey,key=e.key.toLowerCase(),toggle=()=>{
      if(!length)return
      if(ms>=length)c.time(0)
      play(!playing)
    }
    if(!mod&&['q','w','i','o'].includes(key)){
      if(e.shiftKey||e.repeat||c.cancelGesture.current||document.querySelector('.cut-app .pop'))return
      if(key==='q'||key==='w')c.trim(key==='q'?'left':'right')
      else if(view==='full'&&c.rangeKey.current)c.rangeKey.current(key==='i'?'from':'to')
      else return
      e.preventDefault();e.stopImmediatePropagation();return
    }
    const keys:Record<string,()=>unknown>=mod?{
      b:c.cut,z:()=>undo(e.shiftKey),y:()=>undo(true),s:()=>save(true),e:()=>length&&openOutput(),n:()=>modal('new'),
      c:()=>c.copy(),v:()=>c.paste(),x:()=>c.copy(true),d:()=>c.paste(true),a:()=>c.select(f.items.map(i=>i.id)),
      t:()=>c.insertText(),o:()=>openLocal()
    }:{
      delete:()=>c.remove(e.shiftKey),backspace:()=>c.remove(e.shiftKey),' ':toggle,
      arrowleft:()=>seek(atFrame(ms-(e.shiftKey?10:1)*frameMS(f.fps),f.fps)),
      arrowright:()=>seek(Math.min(length,atFrame(ms+(e.shiftKey?10:1)*frameMS(f.fps),f.fps))),
      home:()=>seek(0),end:()=>seek(length),s:()=>c.snapping(!c.snap),m:()=>root.current?.querySelector<HTMLButtonElement>('[title="添加标记 M"]')?.click(),
      escape:()=>view==='full'?c.pick():setView('full'),f:()=>setView(view==='full'?'cinema':'full'),
      '?':()=>modal('keys')
    }
    if(!Object.hasOwn(keys,key))return
    e.preventDefault();e.stopImmediatePropagation();void keys[key]()
  },true)
  const resize=(e:React.PointerEvent)=>{
    if(!root.current)return
    const rect=root.current.getBoundingClientRect()
    const move=(event:PointerEvent)=>ratio(limit(100*(event.clientY-rect.top-46)/(rect.height-46),34,76))
    const up=()=>{window.removeEventListener('pointermove',move);window.removeEventListener('pointerup',up)}
    window.addEventListener('pointermove',move);window.addEventListener('pointerup',up)
    e.preventDefault()
  }
  const title=stamp.startsWith('保存失败')
  return <div className={'cut-app col mode-'+view} ref={root} inert={c.opening} style={c.opening?{display:'none'}:undefined}>
    {dialog==='record'?<Voice close={close}/>:<header className="cut-header bar">
      <div className="row small-gap">
        <button className="btn small flat" onClick={c.back}><Folders/>工程</button>
        {c.origin?.production&&<button className="btn small tinted" disabled={c.returning}
          title="保存当前工程，若版本已改变则刷新审片并返回原镜头" onClick={c.returnToReview}>
          {c.returning?<Spinner/>:'返回审片'}</button>}
        <IconButton title="新建工程 Ctrl+N" onClick={()=>modal('new')}><FilePlus2/></IconButton>
        <IconButton title="保存历史版本 Ctrl+S" onClick={()=>save(true)}><Save/></IconButton>
        <IconButton title="另存工程副本" onClick={c.duplicate}><Files/></IconButton>
        <IconButton title="历史版本" onClick={versions}><History/></IconButton>
        <i/>
        <IconButton title="撤销 Ctrl+Z" disabled={!canUndo} onClick={()=>undo()}><Undo2/></IconButton>
        <IconButton title="重做 Ctrl+Shift+Z" disabled={!canRedo} onClick={()=>undo(true)}><Redo2/></IconButton>
      </div>
      <button className="film-name" aria-label="修改工程名称" onClick={rename} title="修改工程名称"><strong className="ellipsis">{f.name}</strong><PenLine/></button>
      <div className="row small-gap">
        <button className={'save-stamp '+(title?'negative':'')} disabled={!title} onClick={c.duplicate}>{stamp}</button>
        <IconButton title="剪辑快捷键" onClick={()=>modal('keys')}><Keyboard/></IconButton>
        <button className="btn primary small" disabled={!length} onClick={openOutput}><ArrowUpFromLine/>导出</button>
      </div>
    </header>}
    <div className="cut-upper" inert={dialog==='record'} style={{flexBasis:view==='cinema'?'100%':position+'%'}}>
      <Bin record={record}/>
      <Monitor/>
      <Inspector/>
    </div>
    <div className="rail-resizer" inert={dialog==='record'} onPointerDown={resize} onDoubleClick={()=>ratio(58)}/>
    <Tracks record={record} disabled={dialog==='record'}/>
    {typeof dialog==='object'&&<Output films={[dialog.film]} close={close} ready={()=>save()} selection={dialog.selection}/>}
    {dialog==='new'&&<CreateFilm close={close} after={c.ready}/>}
    {dialog==='history'&&<Versions {...f} close={close}/>}
    {dialog==='keys'&&<Layer title="剪辑快捷键" close={close}>
      <div className="key-help">{[['播放 / 暂停','Space'],['逐帧移动','← / →'],['跳十帧','Shift + ← / →'],['首尾','Home / End'],['分割','Ctrl + B'],
        ['修左端 / 右端至播放头','Q / W'],['素材选段入点 / 出点','I / O'],
        ['框选片段','Shift + 拖动空白处'],['批量选择','Shift 或 Ctrl + 单击'],['删除 / 波纹删除','Delete / Shift + Delete'],['撤销 / 重做','Ctrl + Z / Ctrl + Y'],['复制 / 粘贴','Ctrl + C / Ctrl + V'],
        ['创建重复片段','Ctrl + D'],['添加文字','Ctrl + T'],['标记 / 吸附','M / S'],['切换监视器','F'],['存历史版本 / 导出','Ctrl + S / Ctrl + E']].map(([a,b])=>
        <div className="bar" key={a}><span>{a}</span><kbd>{b}</kbd></div>)}</div>
      <small>拖动轨道片段的左右边缘可以修剪。轮廓高亮的片段可以在预览中直接拖动位置。</small>
    </Layer>}
  </div>
}
export function Workbench({start}:{start:Start}){
  const c=useCut(start)
  if(c.loading)return <Empty icon={<Spinner/>} title="打开工程…"/>
  if(c.failure)return <Empty title="工程暂时无法打开"><button className="btn" onClick={c.back}>查看工程与历史版本</button></Empty>
  return <Cut.Provider value={c}>
    {c.opening&&<Empty icon={<Spinner/>} title="打开工程…"/>}
    <Session key={c.film.id}/>
  </Cut.Provider>
}
