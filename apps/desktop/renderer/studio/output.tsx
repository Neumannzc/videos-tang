import {useEffect,useState} from 'react'
import {ArrowUpFromLine,Bookmark,FolderOpen,RefreshCw,Trash2} from 'lucide-react'
import {call,clock,desk,IconButton,Select,Spinner,type Job} from '../common'
import {Layer,NumberBox,Pick,Sizes,TimeField,useShelf} from './fields'
import {exportDefaults,formatTime,total,type Film,type RenderSettings} from '../../../../packages/studio/model'
import type {FilmCard} from '../../../../packages/studio/model'

export const codecs={h264:'H.264 · MP4',hevc:'H.265 · MP4',aac:'AAC · M4A',wav:'WAV · PCM',mp3:'MP3'}
export const devices={auto:'自动优先 GPU',cpu:'CPU 软件编码',nvenc:'NVIDIA NVENC'}
export function GPU(){
  const [caps,update]=useState<{h264:boolean;hevc:boolean}>()
  const test=(force=false)=>{update(undefined);void call('studio.gpu',{force}).then(update).catch(()=>update({h264:false,hevc:false}))}
  useEffect(()=>{test()},[])
  return <div className="bar gpu-status"><small>{!caps?'正在试编码…':caps.h264||caps.hevc?'NVENC 可用 · '+[caps.h264?'H.264':'',caps.hevc?'H.265':''].filter(Boolean).join(' / '):'未检出可用的 NVENC，将使用 CPU'}</small>
    <IconButton title="重新检测硬件编码" onClick={()=>test(true)}><RefreshCw/></IconButton></div>
}
type Exchange={
  id:string;revision:number;name:string;linked:number;fps:number;width:number;height:number;frames:number
  video:number;audio:number;captions:number;markers:number;warnings:number;issues:{id:string;at:number;track:string;name:string;reason:string}[];path?:string
}
export function Output({films,selection,close,ready}:{films:(Film|FilmCard)[];selection?:[number,number];close:()=>void;ready?:()=>Promise<boolean>}){
  const {ask,act,task,lib,toast}=desk()
  const multi=films.length>1
  const single=films[0]
  const length='duration' in single?single.duration:total(single)
  const [s,set]=useState<RenderSettings>(()=>({...exportDefaults({...single,items:[]} as Film),end:length}))
  const [folder,dir]=useState('')
  const [busy,wait]=useState(false)
  const [handoff,result]=useState<Exchange>()
  const [custom,choose]=useState('')
  const [native,same]=useState(multi)
  const shelf=useShelf<RenderSettings>('output')
  const video=s.codec==='h264'||s.codec==='hevc'
  function change(v:Partial<RenderSettings>){set(prev=>({...prev,...v}))}
  const save=async()=>{
    const name=await ask({title:'保存导出预设',value:custom||'我的导出',accept:'保存'})
    if(name){shelf.put(name,{...s,name:'',start:0,end:0});choose(name);toast('已保存预设')}
  }
  const send=async()=>{
    wait(true)
    try{
      if(ready&&!await ready())return
      const rows=films.map(f=>({id:f.id,settings:{...s,...(native?{width:f.width,height:f.height,fps:f.fps}:{}),
        ...(multi?{start:0,end:'duration' in f?f.duration:total(f),name:f.name}:{name:s.name.trim()})}}))
      const jobs=await act<Job[]>('studio.render',{rows,folder})
      if(jobs?.[0]){close();task(jobs[0])}
    }finally{wait(false)}
  }
  const exchange=async(exporting:boolean)=>{
    wait(true)
    try{
      if(ready&&!await ready())return
      const value=await act<Exchange>('studio.exchange',{op:exporting?'export':'inspect',id:single.id,revision:handoff?.revision,folder})
      if(value)result(value)
    }finally{wait(false)}
  }
  const destination=<>
    <div className="bar"><h4>保存位置</h4><button disabled={busy} className="link" onClick={async()=>{
      const d=await act('folder',{kind:'render'});if(d)dir(d)
    }}><FolderOpen/>更改目录</button></div>
    <small className="selectable">{folder||lib.workspace+'/exports'}</small>
  </>
  if(handoff)return <Layer title="交接剪辑工程" close={()=>{if(!busy)close()}} css="output-panel exchange-panel">
    <div className="m-dialog-body scroll">
      <h3>{handoff.name} · v{handoff.revision}</h3>
      <small>完整时间线 · {handoff.width} × {handoff.height} · {+handoff.fps.toFixed(3)} fps · {handoff.frames} 帧</small>
      <div className="exchange-stat row wrap">
        <b>{handoff.video} 条视频轨</b><b>{handoff.audio} 条音轨</b><b>{handoff.captions} 句字幕</b><b>{handoff.markers} 个标记</b>
      </div>
      <p>用 Kdenlive 请直接打开 <b>timeline.kdenlive</b>，其他软件可导入 <b>timeline.otio</b>。{handoff.captions>0&&'字幕另存为 subtitles.srt。'}</p>
      <small>文件中包含原片的本机绝对路径，交接目录没有媒体副本。跨设备请另带原片并按 sources.json 重连。需要完整备份请用工程包。</small>
      <small>Kdenlive 25.12.3 通过 OTIO 导入后另存可能丢失入点。另存后请检查片尾和渲染范围。</small>
      {handoff.warnings>0&&<>
        <h4>需要复核的片段 · {handoff.warnings}</h4>
        <small>变速、倒放、定格用等长空位标明，效果和文字样式需重建。详细清单见交接说明。</small>
        <div className="exchange-issues">{handoff.issues.map(v=><div key={v.id}>
          <b>{formatTime(v.at)}　{v.track} · {v.name}</b><small>{v.reason}</small></div>)}
          {handoff.issues.length<handoff.warnings&&<small>此处仅显示前 {handoff.issues.length} 条</small>}
        </div>
      </>}
      {!handoff.linked&&<small className="negative">没有可交接的常速音视频片段。</small>}
      {handoff.path?<div className="stack"><h4>交接文件已保存</h4><small className="selectable">{handoff.path}</small></div>:destination}
    </div>
    <footer className="row end">
      {handoff.path?<button className="btn primary" onClick={close}>完成</button>:<>
        <button className="link grow" disabled={busy} onClick={()=>exchange(false)}>重新检查</button>
        <button className="btn" disabled={busy} onClick={()=>result(undefined)}>返回</button>
        <button className="btn primary" disabled={busy||!handoff.linked} onClick={()=>exchange(true)}>
          {busy?<Spinner/>:<ArrowUpFromLine/>}保存交接文件</button>
      </>}
    </footer>
  </Layer>
  return <Layer title={multi?'批量导出 · '+films.length+' 个工程':'导出成片'} close={close} css="output-panel">
    <div className="m-dialog-body scroll">
      {!multi&&<div className="bar"><small>转到其他软件继续剪辑</small>
        <button className="link" disabled={busy} onClick={()=>exchange(false)}>交接 OTIO / Kdenlive</button></div>}
      <div className="row small-gap"><Select label="我的导出预设" css="grow" value={custom} change={val=>{
        const item=shelf.values.find(v=>v.name===val)
        choose(val)
        if(item){set({...item.value,start:s.start,end:s.end,name:s.name});same(false)}
      }}><option value="">自定义设置</option>{shelf.values.map(v=><option key={v.name}>{v.name}</option>)}</Select>
        <IconButton title="保存导出预设" onClick={save}><Bookmark/></IconButton>
        {!!custom&&<IconButton title="删除预设" onClick={()=>{shelf.put(custom);choose('')}}><Trash2/></IconButton>}</div>
      {!multi&&<label className="m-field"><span>文件名</span><input aria-label="文件名" value={s.name} onChange={e=>change({name:e.target.value})}/></label>}
      <Pick label="输出格式" value={s.codec} options={codecs} set={codec=>change({codec})}/>
      {video&&<>
        {multi&&<label className="tick row"><input type="checkbox" checked={native} onChange={e=>same(e.target.checked)}/>每个工程保留自己的画布和帧率</label>}
        {!native&&<Sizes {...s} set={change}/>}
        <NumberBox label="视频码率" min={0} max={250} step={.5} unit="Mbps" value={s.bitrate} set={bitrate=>change({bitrate})}/>
        <small>0 为自动。更改宽高比后，画面按新画布合成。</small>
        <Pick label="编码设备" value={s.device} options={devices} set={device=>change({device})}/>
        <GPU/>
        <label className="tick row"><input type="checkbox" aria-label="复用成片画面" checked={!!s.reuse}
          onChange={e=>change({reuse:e.target.checked})}/>复用成片画面 · 试用</label>
        <small>适合多次修改。首次导出可能较慢，之后只重算有变化的画面，每次重新混音。与预览共用 2 GiB 缓存。</small>
      </>}
      {s.codec!=='wav'&&<NumberBox label="音频码率" value={s.audioBitrate} min={32} max={320} whole step={16} unit="kbps" set={audioBitrate=>change({audioBitrate})}/>}
      {!multi&&<>
        <div className="bar"><h4>导出范围</h4><div className="row"><button className="link" onClick={()=>change({start:0,end:length})}>完整时间线</button>
          {selection&&<button className="link" onClick={()=>change({start:selection[0],end:selection[1]})}>所选片段</button>}</div></div>
        <div className="m-two times"><TimeField label="起点" value={s.start} set={start=>change({start})}/><TimeField label="终点" value={s.end} set={end=>change({end})}/></div>
        {(s.end>length||s.end<=s.start)&&<small className="negative">范围需在 0 至 {clock(length,true)} 之间</small>}
      </>}
      {destination}
    </div>
    <footer className="row end"><small className="grow">{multi?'按工程名保存':clock(s.end-s.start,true)}</small>
      <button className="btn" onClick={close}>取消</button>
      <button className="btn primary" disabled={busy||!multi&&(!s.name.trim()||s.end>length||s.end<=s.start)} onClick={send}>{busy?<Spinner/>:<ArrowUpFromLine/>}加入导出队列</button>
    </footer>
  </Layer>
}
