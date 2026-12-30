import {useEffect,useState} from 'react'
import {ArrowLeft,ArrowRight,ChevronLeft,ChevronRight,Diamond,FlipHorizontal,FlipVertical,Link2,Lock,RefreshCw,Trash2} from 'lucide-react'
import {clock,desk,IconButton,Notice,Select} from '../common'
import {blankCrop,canPlace,defaultText,endOf,fitLength,flat,homePose,kindOf,lane,limit,ordered,overlap,putKey,retime,span,trackOf,trimEdge,tween,usable,
  textRole,type Grade,type Item,type Key,type Mask,type Point,type Style,type Tween} from '../../../../packages/studio/model'
import {Box,Color,CropBox,NumberBox,Pick,Sizes,Tick,TimeField} from './fields'
import {Proofread} from './proofread'
import {AttributesPanel} from './attributes'
import {cutDesk} from './cut'

export const fits={contain:'适应画布',cover:'铺满画布',stretch:'拉伸至画布'}
const transitions={cut:'无',fade:'淡入淡出',dissolve:'叠化',wipe:'擦除',zoom:'缩放',slide:'滑动',flash:'闪白'}
const visual=(i:Item)=>i.kind==='video'||i.kind==='image'

function Keyframes({i}:{i:Item}){
  const {ms,modify,seek}=cutDesk()
  const t=limit(ms-i.start,0,i.length),now=tween(i,t)
  const key=i.keys.find(k=>k.at===t),before=i.keys.findLast(k=>k.at<t),next=i.keys.find(k=>k.at>t)
  const update=(ease?:Key['ease'])=>modify(v=>putKey(v,t,{},ease))
  return <div className="keyframe-panel">
    <div className="bar">
      <small>{i.keys.length?'关键帧 · '+i.keys.length:'关键帧'}</small>
      <div className="row small-gap">
        <IconButton title="前一关键帧" disabled={!before} onClick={()=>seek(i.start+before!.at)}><ChevronLeft/></IconButton>
        <IconButton title={key?'删除此关键帧':'添加关键帧'} active={!!key} onClick={()=>key?modify(v=>{v.keys=v.keys.filter(k=>k.at!==t);if(!v.keys.length)Object.assign(v,now)}):update()}><Diamond fill={key?'currentColor':'none'}/></IconButton>
        <IconButton title="后一关键帧" disabled={!next} onClick={()=>seek(i.start+next!.at)}><ChevronRight/></IconButton>
      </div>
    </div>
    {!!i.keys.length&&<>
      <Pick label="插值" value={key?.ease||before?.ease||'linear'} options={{linear:'线性',smooth:'缓入缓出',hold:'保持'}} set={update}/>
      <div className="row wrap small-gap">{i.keys.map(v=><button className={'key-chip '+(key===v?'active':'')} key={v.at} onClick={()=>seek(i.start+v.at)}>◆ {clock(v.at,true).slice(3)}</button>)}</div>
      <button className="link" onClick={()=>modify(v=>{v.keys=[];Object.assign(v,now)})}>保留当前值，清除关键帧</button>
    </>}
  </div>
}
function usePose(i:Item){
  const {ms,modify}=cutDesk(),t=limit(ms-i.start,0,i.length)
  const set=(field:keyof Tween,n:number)=>modify(v=>{
    if(v.keys.length)putKey(v,t,{[field]:n})
    else v[field]=n
  },'pose'+field)
  return {value:tween(i,t),set}
}
function Transform({i}:{i:Item}){
  const {modify,ms}=cutDesk(),{value,set}=usePose(i)
  const change=(p:Partial<Item>)=>modify(v=>Object.assign(v,p))
  return <>
    <Keyframes i={i}/>
    <Box title="变换">
      {visual(i)&&<Pick label="填充" value={i.fit} options={fits} set={fit=>change({fit})}/>}
      <NumberBox label="缩放" min={.1} max={500} step={1} unit="%" value={value.scale} set={v=>set('scale',v)} slide/>
      <div className="m-two"><NumberBox label="X" unit="%" min={-300} max={300} step={.5} value={value.x} set={v=>set('x',v)}/>
        <NumberBox label="Y" unit="%" min={-300} max={300} step={.5} value={value.y} set={v=>set('y',v)}/></div>
      <NumberBox label="旋转" min={-360} max={360} unit="°" value={value.angle} set={v=>set('angle',v)} slide/>
      <NumberBox label="不透明度" min={0} max={100} unit="%" value={value.opacity} set={v=>set('opacity',v)} slide/>
      <div className="bar">
        <div className="row small-gap"><IconButton title="水平翻转" active={i.flipX} onClick={()=>change({flipX:!i.flipX})}><FlipHorizontal/></IconButton>
          <IconButton title="垂直翻转" active={i.flipY} onClick={()=>change({flipY:!i.flipY})}><FlipVertical/></IconButton></div>
        <button className="link" onClick={()=>modify(v=>{
          const values={...homePose(),gain:value.gain}
          if(i.keys.length)putKey(v,ms-i.start,values);else Object.assign(v,values)
          v.flipX=v.flipY=false
        })}>重置变换</button>
      </div>
      {visual(i)&&<Tick label="模糊背景填充" value={i.backdrop} set={backdrop=>change({backdrop})}/>}
    </Box>
    {visual(i)&&<Box title="自由裁剪">
      <CropBox value={i.crop} set={crop=>change({crop})}/><button className="link" onClick={()=>change({crop:blankCrop()})}>重置裁剪</button>
    </Box>}
  </>
}
function Timing({i}:{i:Item}){
  const {film,modify,asset,seek,freeze}=cutDesk()
  const a=asset(i.asset),list=ordered(film,i.track),idx=list.indexOf(i)
  const shift=(dir:number)=>modify((v,f)=>{
    const earlier=f.items.find(it=>it.id===list[Math.min(idx,idx+dir)].id)!,later=f.items.find(it=>it.id===list[Math.max(idx,idx+dir)].id)!
    const at=earlier.start,end=endOf(later)
    later.start=at;earlier.start=end-earlier.length;seek(v.start)
  })
  const options=Object.fromEntries(film.tracks.filter(t=>!t.locked&&t.kind===lane(i)).map(t=>[t.id,t.name]))
  return <>
    <Box title="时间与顺序">
      <Pick label="轨道" options={options} value={i.track} set={id=>modify((v,f)=>{
        if(!canPlace(f,id,v.start,v.length,[v.id]))throw Error('目标轨道上已有片段。')
        v.track=id
      })}/>
      <TimeField label="位置" value={i.start} set={n=>modify(v=>{v.start=n})}/>
      <TimeField label="时长" value={i.length} set={n=>modify((v,f)=>{
        if(usable(v)&&!v.freeze)trimEdge(f,v,'right',v.start+n,a?.duration||0)
        else fitLength(f,v,n)
      })}/>
      {a&&usable(i)&&<TimeField label="源入点" value={i.offset} set={n=>modify(v=>{
        if(n>=a.duration||span(i)+n>a.duration+3)throw Error('源片段时长不足，请先缩短片段。')
        v.offset=n
      })}/>}
      <div className="bar"><button className="btn small" disabled={idx===0} onClick={()=>shift(-1)}><ArrowLeft/>前移一段</button>
        <button className="btn small" disabled={idx===list.length-1} onClick={()=>shift(1)}>后移一段<ArrowRight/></button></div>
    </Box>
    {usable(i)&&!i.freeze&&<Box title="变速">
      <NumberBox label="恒定倍速" value={i.speed} min={.125} max={8} step={.125} set={n=>modify((v,f)=>retime(f,v,n),'speed')}/>
      <div className="m-two">
        <NumberBox label="起速" value={i.speed} min={.125} max={8} step={.125} set={n=>modify((v,f)=>retime(f,v,n,v.endSpeed),'fromSpeed')}/>
        <NumberBox label="末速" value={i.endSpeed} min={.125} max={8} step={.125} set={n=>modify((v,f)=>retime(f,v,v.speed,n),'endSpeed')}/>
      </div>
      <small>起速与末速之间线性变化，声音音调跟随速度。</small>
      <div className="bar"><Tick label="倒放" value={i.reverse} set={val=>modify(v=>v.reverse=val)}/>
        {i.kind==='video'&&<button className="btn small" onClick={freeze}>插入定格</button>}</div>
    </Box>}
  </>
}
function Audio({i}:{i:Item}){
  const {modify,detach}=cutDesk(),{value,set}=usePose(i)
  return <>
    <Keyframes i={i}/>
    <Box title="混音">
      <NumberBox label="片段音量" min={0} max={400} unit="%" value={value.gain} set={v=>set('gain',v)} slide/>
      <NumberBox label="淡入" min={0} max={i.length} step={50} whole unit="ms" value={i.fadeIn} set={n=>modify(v=>{v.fadeIn=n;delete v.fadeInAt},'fadeIn')} slide/>
      <NumberBox label="淡出" min={0} max={i.length} step={50} whole unit="ms" value={i.fadeOut} set={n=>modify(v=>{v.fadeOut=n;delete v.fadeOutAt},'fadeOut')} slide/>
      <Tick label="片段静音" value={i.silent} set={val=>modify(v=>v.silent=val)}/>
      <Tick label="其他轨道发声时自动压低" value={i.duck} set={val=>modify(v=>v.duck=val)}/>
      {i.kind==='video'&&<button className="btn small" disabled={i.silent} onClick={detach}>分离原声至音频轨</button>}
    </Box>
    <Timing i={i}/>
  </>
}

function Coloring({i}:{i:Item}){
  const {modify}=cutDesk()
  const controls:[keyof Grade,string,number,number][]=[['light','亮度',-100,100],['contrast','对比度',-100,200],['saturation','饱和度',0,300],
    ['warmth','色温',-100,100],['hue','色相',-180,180],['shadows','阴影',-100,100],['highlights','高光',-100,100],['blur','模糊',0,60]]
  return <Box title="画面调节">
    {controls.map(([k,label,min,max])=><NumberBox key={k} {...{label,min,max}} value={i.grade[k]} slide set={n=>modify(v=>v.grade[k]=n,k)}/>)}
    <button className="btn small" onClick={()=>modify(v=>v.grade=flat())}><RefreshCw/>重置</button>
    <AttributesPanel key={i.id} i={i}/>
  </Box>
}
function Masking({i}:{i:Item}){
  const {modify}=cutDesk()
  const m=i.mask,set=(p:Partial<Mask>)=>modify(v=>Object.assign(v.mask,p),'mask'+Object.keys(p)[0])
  return <Box title="蒙版">
    <Pick label="形状" value={m.type} options={{none:'关闭',rect:'矩形',circle:'椭圆',polygon:'自定义多边形'}} set={type=>set({type})}/>
    {m.type!=='none'&&<>
      {m.type==='polygon'?<>
        <small>按画面宽高百分比输入有序的 X、Y 坐标。</small>
        {m.points.map(([x,y],k)=>{
          const point=(x:number,y:number)=>set({points:m.points.map((p,n):Point=>n===k?[x,y]:p)})
          return <div key={k} className="row small-gap poly-point"><NumberBox label="X" value={x} min={0} max={100} set={x=>point(x,y)}/>
            <NumberBox label="Y" value={y} min={0} max={100} set={y=>point(x,y)}/>
            <IconButton title="删除顶点" disabled={m.points.length<=3} onClick={()=>set({points:m.points.filter((_,n)=>n!==k)})}><Trash2/></IconButton></div>
        })}
        <button className="link" disabled={m.points.length>=80} onClick={()=>set({points:[...m.points,[50,50]]})}>添加顶点</button>
      </>:([['cx','中心 X'],['cy','中心 Y'],['w','宽度'],['h','高度']] as const).map(([key,label])=>
        <NumberBox key={key} label={label} min={key.length===1?.1:0} max={key.length===1?200:100} value={m[key]} set={n=>set({[key]:n})} unit="%" slide/>)}
      <NumberBox label="羽化" min={0} max={50} value={m.soft} set={soft=>set({soft})} slide/>
      <Tick label="反转选区" value={m.invert} set={invert=>set({invert})}/>
    </>}
  </Box>
}
function Effects({i}:{i:Item}){
  const {modify,film,change,pick}=cutDesk()
  const {ask}=desk()
  const join=async()=>{
    if(!await ask({title:'创建动态交叠',description:'前后两段将同时播放，声音交叉淡化。新轨道保留后段的开头，本轨后续片段将提前 '+clock(i.introMs,true)+'，其他配音和字幕保持原位。',accept:'创建交叠'}))return
    let head:Item
    if(change(next=>{head=overlap(next,i.id)}))pick(head!,true)
  }
  const connects=visual(i)&&film.items.some(v=>v.track===i.track&&endOf(v)===i.start)
  return <Box title="片段转场">
    <Pick label="入场" value={i.intro} set={v=>modify(it=>{it.intro=v;delete it.introAt})} options={transitions}/>
    <NumberBox label="入场时长" unit="ms" min={1} max={60000} value={i.introMs} set={n=>modify(v=>{v.introMs=n;delete v.introAt})} whole/>
    <Pick label="出场" value={i.outro} set={v=>modify(it=>{it.outro=v;delete it.outroAt})} options={transitions}/>
    <NumberBox label="出场时长" unit="ms" min={1} max={60000} value={i.outroMs} set={n=>modify(v=>{v.outroMs=n;delete v.outroAt})} whole/>
    {visual(i)&&<small>首尾相接时默认从前段末帧过渡。选择叠化、擦除、滑动或缩放后，可以让两段同时播放。</small>}
    {connects&&<button className="btn small" onClick={join} disabled={!['dissolve','wipe','slide','zoom'].includes(i.intro)}>创建动态交叠</button>}
  </Box>
}
function Typography({i}:{i:Item}){
  const {modify}=cutDesk()
  const s=i.style,set=(p:Partial<Style>)=>modify(v=>Object.assign(v.style,p),'style'+Object.keys(p)[0])
  return <>
    <Pick label="文字用途" value={textRole(i)} set={role=>modify(v=>v.textRole=role)} options={{subtitle:'字幕',title:'标题',text:'普通文字'}}/>
    <Proofread i={i}/>
    <Box title="字幕样式">
      <Pick label="字体" value={s.font} set={font=>set({font})} options={{sans:'黑体',serif:'宋体',mono:'等宽',wen:'文泉驿微米黑'}}/>
      <Pick label="对齐" value={s.align} set={align=>set({align})} options={{left:'左对齐',center:'居中',right:'右对齐'}}/>
      <NumberBox label="字号" min={.2} max={50} step={.2} slide unit="%" value={s.size} set={size=>set({size})}/>
      <div className="row wrap">
        <Tick label="粗体" value={s.bold} set={bold=>set({bold})}/><Tick label="斜体" value={s.italic} set={italic=>set({italic})}/>
        <Tick label="阴影" value={s.shadow} set={shadow=>set({shadow})}/>
      </div>
      <Color label="文字" value={s.color} set={color=>set({color})}/>
      <Color label="描边" value={s.edge} set={edge=>set({edge})}/>
      <NumberBox label="描边粗细" min={0} max={40} value={s.stroke} set={stroke=>set({stroke})} slide/>
      <Color label="背景" value={s.background} set={background=>set({background})}/>
      <NumberBox label="底色强度" min={0} max={100} value={s.box} set={box=>set({box})} slide/>
      <button className="link" onClick={()=>set(defaultText())}>重置样式</button>
    </Box>
    <AttributesPanel key={i.id+textRole(i)} i={i}/>
  </>
}

function CanvasSettings(){
  const {film:f,change,items,ms,seek,row}=cutDesk()
  const t=f.tracks.find(t=>t.id===row)
  return <>
    <Box title="工程画布">
      <Sizes {...f} set={p=>change(next=>Object.assign(next,p))}/>
      <Color label="背景颜色" value={f.background} set={v=>change(n=>n.background=v,'background')}/>
      <TimeField label="播放头" value={ms} set={seek}/>
      <textarea aria-label="工程备注" placeholder="工程备注" rows={3} maxLength={2048} value={f.note} onChange={e=>change(next=>next.note=e.target.value,'note')}/>
    </Box>
    {t&&t.kind!=='text'&&<Box title={t.name}>
      <NumberBox label="轨道音量" min={0} max={400} value={t.gain} unit="%" slide set={n=>change(f=>{
        if(t.locked)throw Error('请先解锁轨道。')
        f.tracks.find(v=>v.id===t.id)!.gain=n
      },'track-gain')}/>
    </Box>}
    {!items.length&&<small>选择时间线上的片段来调整画面、声音或文字。同一位置上，靠下的画面轨覆盖靠上的画面轨。</small>}
  </>
}
function Relink({i}:{i:Item}){
  const {lib,act,ask}=desk(),{change,asset}=cutDesk()
  const source=asset(i.asset)
  const [id,choose]=useState('')
  const options=lib.assets.filter(a=>!a.trashed&&!a.missing&&(kindOf(a)===i.kind||i.kind==='audio'&&a.audio))
  const assign=async()=>{
    const a=asset(id)
    if(!a||!await ask({title:'替换工程引用',description:'将工程内该素材的所有引用换为「'+a.title+'」，保留各段时间与效果。',accept:'替换'}))return
    change(f=>{
      for(const v of f.items.filter(v=>v.asset===i.asset)){
        if(trackOf(f,v).locked)throw Error('请先解锁引用该素材的轨道。')
        if(v.offset+span(v)>a.duration+4&&v.kind!=='image')throw Error('替换素材的长度不足。')
        if(kindOf(a)!==v.kind&&!(v.kind==='audio'&&a.audio))throw Error('替换素材的类型不匹配。')
        v.asset=a.id;v.sha=a.sha;v.name=a.title.slice(0,256)
      }
    })
  }
  return <Box title="重新关联素材">
    <Notice>引用的文件已移动、被修改或移入回收站。</Notice>
    {source?.missing&&<button className="btn small" onClick={()=>act('reconnect',{id:source.id})}>{source.trashed?'重新定位回收站文件':'选择原文件'}</button>}
    {source?.trashed&&!source.missing&&<button className="btn small" onClick={()=>act('asset',{id:source.id,op:'restore'})}>从回收站恢复</button>}
    <Select value={id} label="替换素材" change={choose}><option value="">从库中选一个替代文件</option>{options.map(v=><option key={v.id} value={v.id}>{v.title}</option>)}</Select>
    <button className="btn small" disabled={!id} onClick={assign}><Link2/>替换引用</button>
  </Box>
}
export function Inspector(){
  const {current:i,asset,panel,tab,locked}=cutDesk()
  const a=asset(i?.asset),missing=i?.asset&&(!a||a.trashed||a.missing||a.sha!==i.sha)
  const panels=i?[...(i.kind==='text'?['文字']:[]),...(i.kind!=='audio'?['基础','转场']:[]),
    ...(i.kind!=='text'&&a?.audio&&!i.freeze?['音频']:[]),...(visual(i)?['调色','蒙版']:[]),'画布']:['画布']
  const selected=panels.includes(panel)?panel:panels[0]
  useEffect(()=>{if(!panels.includes(panel))tab(panels[0])},[i?.id,panel])
  return <aside className="properties col">
    <div className="prop-tabs">{panels.map(label=><button key={label} className={selected===label?'pick':''} onClick={()=>tab(label)}>{label}</button>)}</div>
    <div className="prop-body grow scroll" key={selected}>
      {i&&selected!=='画布'&&<div className="bar"><b className="ellipsis">{i.name}</b><small>{clock(i.length,true).slice(3)}</small></div>}
      {selected==='画布'?<CanvasSettings/>:i&&<>
        {locked?<div className="row"><Lock/>已锁定轨道</div>:missing?<Relink i={i}/>:<>
          {selected==='基础'&&<><Transform i={i}/><Timing i={i}/></>}
          {selected==='调色'&&<Coloring i={i}/>}
          {selected==='蒙版'&&<Masking i={i}/>}
          {selected==='转场'&&<Effects i={i}/>}
          {selected==='音频'&&<Audio i={i}/>}
          {selected==='文字'&&<><Typography i={i}/><Timing i={i}/></>}
        </>}
      </>}
    </div>
  </aside>
}
