import {useEffect,useLayoutEffect,useMemo,useRef,useState,type PointerEvent as RP} from 'react'
import {ArrowDown,ArrowUp, AudioLines,Copy,Eye,EyeOff,Focus,Lock,Magnet,Mic,Minus,MoreHorizontal,Plus,
  Scissors,Trash2,Type,Unlock,Video,Volume2,VolumeX,ZoomIn,ZoomOut,Flag,Map as MapIcon,Clipboard,PanelRightClose} from 'lucide-react'
import {call,clock,desk,IconButton,pic,type Asset} from '../common'
import {atFrame,endOf,formatTime,lane,limit,ordered,sourceTime,trackOf,trimEdge,type Item,type Track} from '../../../../packages/studio/model'
import {cutDesk} from './cut'
import {states} from './previews'
import {Overview} from './overview'

const waves=new Map<string,number[]>()
// Tracks are ordered and non-overlapping. Retain a half-screen margin on
// either side and keep a dragging clip mounted even outside that window.
function inWindow(list:Item[],from:number,to:number,pinned?:Set<string>){
  if(pinned?.size)return list.filter(i=>pinned.has(i.id)||endOf(i)>=from&&i.start<to)
  let lo=0,hi=list.length
  while(lo<hi){
    const mid=(lo+hi)>>1
    if(endOf(list[mid])<from)lo=mid+1
    else hi=mid
  }
  let end=lo
  while(end<list.length&&list[end].start<to)end++
  return list.slice(lo,end)
}
function Strip({i,a,width,begin,end}:{i:Item;a:Asset;width:number;begin:number;end:number}){
  const [points,show]=useState<number[]>([])
  const first=sourceTime(i,begin),last=sourceTime(i,end)
  const from=Math.floor(Math.min(first,last)),length=Math.min(180000,Math.ceil(Math.abs(last-first)),a.duration-from)
  useEffect(()=>{
    if(!a.audio||i.freeze||i.silent||length<1||a.missing||a.trashed){show([]);return}
    const key=a.sha+'-'+from+'-'+length
    if(waves.has(key)){show(waves.get(key)!);return}
    show([])
    let stale=false
    const t=setTimeout(()=>{
      void call<number[]>('wave',{id:a.id,start:from,span:length}).then(v=>{
        if(waves.size>180)waves.delete(waves.keys().next().value!)
        waves.set(key,v)
        if(!stale)show(v)
      }).catch(()=>{})
    },200)
    return ()=>{stale=true;clearTimeout(t)}
  },[a.id,a.sha,a.missing,a.trashed,i.silent,i.freeze,from,length])
  const d=useMemo(()=>{
    if(!points.length||length<=0)return ''
    return points.map((_,n)=>{
      const delta=(sourceTime(i,begin+(end-begin)*n/points.length)-from)/length
      const v=points[Math.round(delta*(points.length-1))]||0,h=Math.max(.1,Math.sqrt(v/128)*13)
      return 'M'+n+' '+(14-h).toFixed(1)+'v'+(2*h).toFixed(1)
    }).join('')
  },[points,i.speed,i.endSpeed,i.reverse,i.length,from,length,begin,end])
  const count=Math.min(10,Math.max(1,Math.floor(width/95)))
  return <>
    {i.kind!=='audio'&&<div className="track-frames">{Array.from({length:count},(_,n)=><img key={n} alt="" loading="lazy" src={pic(a.id,i.kind==='image'?0:
      Math.round(sourceTime(i,begin+(end-begin)*(n+.42)/count)/100)*100)}/>)}</div>}
    {!!points.length&&d&&<svg className="track-waves" viewBox={'0 0 '+points.length+' 28'} preserveAspectRatio="none"><path d={d} stroke="currentColor" fill="none" strokeWidth="1"/></svg>}
  </>
}
function RowInfo({t}:{t:Track}){
  const {film,change,chooseRow,row}=cutDesk(),{ask}=desk()
  const [show,menu]=useState(false)
  const idx=film.tracks.indexOf(t)
  const toggle=(prop:'muted'|'locked'|'hidden')=>change(next=>{next.tracks[idx][prop]=!t[prop]})
  const shift=(n:number)=>{change(next=>{const [a]=next.tracks.splice(idx,1);next.tracks.splice(idx+n,0,a)});menu(false)}
  const rename=async()=>{
    menu(false)
    const v=await ask({title:'轨道名称',value:t.name,accept:'确定'})
    if(v)change(next=>{next.tracks[idx].name=v.slice(0,48)})
  }
  const remove=async()=>{
    menu(false)
    if(film.items.some(i=>i.track===t.id)&&!await ask({title:'移除轨道',description:'同时从时间线移除此轨道上的所有片段。源文件会保留。',accept:'移除',danger:true}))return
    change(next=>{next.items=next.items.filter(i=>i.track!==t.id);next.tracks.splice(idx,1)})
  }
  return <div className={'track-title '+(t.id===row?'chosen ':'')+(show?'menu-open':'')} onClick={()=>chooseRow(t.id)}
    onBlur={e=>{if(!e.currentTarget.contains(e.relatedTarget as Node))menu(false)}}>
    <div className="row small-gap"><span className="track-symbol">{t.kind==='video'?<Video/>:t.kind==='text'?<Type/>:<AudioLines/>}</span>
      <button className="ellipsis grow" title="双击重命名" onDoubleClick={rename}>{t.name}</button>
      <IconButton title={t.name+' · 更多'} onClick={()=>menu(!show)}><MoreHorizontal/></IconButton></div>
    <div className="row small-gap">
      <IconButton title={t.locked?'解锁轨道':'锁定轨道'} active={t.locked} onClick={()=>toggle('locked')}>{t.locked?<Lock/>:<Unlock/>}</IconButton>
      {t.kind!=='audio'&&<IconButton title={t.hidden?'显示轨道':'隐藏轨道'} active={t.hidden} onClick={()=>toggle('hidden')}>{t.hidden?<EyeOff/>:<Eye/>}</IconButton>}
      {t.kind!=='text'&&<IconButton title={t.muted?'恢复轨道声音':'轨道静音'} active={t.muted} onClick={()=>toggle('muted')}>{t.muted?<VolumeX/>:<Volume2/>}</IconButton>}
    </div>
    {show&&<div className={'pop row-pop '+(idx>1?'above':'')}>
      <button disabled={t.locked} onClick={rename}>重命名轨道</button>
      <button disabled={t.locked||idx===0} onClick={()=>shift(-1)}><ArrowUp/>上移一轨</button>
      <button disabled={t.locked||idx===film.tracks.length-1} onClick={()=>shift(1)}><ArrowDown/>下移一轨</button>
      <button className="negative" disabled={t.locked||film.tracks.length===1} onClick={remove}><Trash2/>移除轨道</button>
    </div>}
  </div>
}
export function Tracks({record,disabled=false}:{record:()=>void;disabled?:boolean}){
  const c=cutDesk()
  const {film:f,sel,select,seek,pick,snap,snapping,ms,change,length,row,asset}=c
  const {toast,ask}=desk()
  const [overview,expand]=useState(false),[head,headWidth]=useState(130)
  const [zoom,scale]=useState(76),[viewport,resize]=useState(900)
  const scroller=useRef<HTMLDivElement>(null)
  const {app}=desk()
  const [scroll,left]=useState(0)
  const line=useRef<HTMLDivElement>(null)
  const clearHover=()=>{
    if(line.current)line.current.hidden=true
    c.hover?.current?.()
  }
  useLayoutEffect(()=>{
    clearHover()
    window.addEventListener('blur',clearHover)
    return ()=>{window.removeEventListener('blur',clearHover);clearHover()}
  },[app,f,ms,c.playing,scroll,zoom,c.view])
  const anchor=useRef<HTMLDivElement>(null)
  const [ghost,setGhost]=useState<{ids:string[];delta:number;edge?:'left'|'right';dest?:string}>()
  const [menu,show]=useState(false)
  const [marquee,markArea]=useState<{left:number;top:number;width:number;height:number}>()
  const cancel=useRef<(()=>void)|null>(null)
  useEffect(()=>()=>cancel.current?.(),[app,f])
  const unit=zoom/1000
  const width=Math.max(viewport-148,Math.ceil((length+5000)*unit),Math.ceil((ms+3000)*unit))
  // WebKitGTK paints very large sticky layers when zooming long films.
  // Only the inert spacer spans the full document. Keep painted layers
  // close to the visible area and translate all times by the same origin.
  const extent=Math.min(width,viewport*2)
  const origin=Math.max(0,Math.min(width-extent,Math.floor(scroll-viewport*.5)))
  const px=(time:number)=>time*unit-origin
  const playhead=useRef<HTMLDivElement>(null)
  const displayed=c.narrating?c.take.current.at??ms:ms
  useLayoutEffect(()=>{
    if(!c.narrating)return
    const take=c.take.current
    take.needle=(t:number)=>{
      if(playhead.current)playhead.current.style.left='calc(var(--head) + '+px(t)+'px)'
    }
    return ()=>{take.needle=undefined}
  },[c.narrating,unit,origin])
  const interval=[10,20,50,100,200,500,1000,2000,5000,10000,15000,30000,60000,120000,300000,600000,1200000,3600000,7200000].find(q=>q*unit>=85)||86400000
  const first=Math.max(0,Math.floor(scroll/unit/interval)-2)
  const marks=Array.from({length:Math.min(80,Math.ceil(viewport/(interval*unit))+4)},(_,n)=>(n+first)*interval)
  const all=useMemo(()=>f.tracks.map(t=>({t,list:ordered(f,t.id)})),[f])
  const selectedIds=useMemo(()=>new Set(sel),[sel])
  const moving=useMemo(()=>new Set(ghost?.ids),[ghost?.ids])
  const visible=useMemo(()=>all.map(({t,list})=>({t,
    list:inWindow(list,origin/unit,(origin+extent)/unit,moving)
  })),[all,origin,extent,unit,moving])
  useLayoutEffect(()=>{
    const div=scroller.current
    if(!div||!c.target)return
    const item=f.items.find(i=>i.id===c.target!.id)
    const pos=(c.target.at??ms)*unit
    if(pos<div.scrollLeft+6||pos>div.scrollLeft+div.clientWidth-165){
      div.scrollLeft=Math.max(0,pos-div.clientWidth*.28)
      left(div.scrollLeft)
    }
    const tr=item&&div.querySelector<HTMLElement>('[data-track="'+item.track+'"]')
    if(tr&&(tr.offsetTop<div.scrollTop+30||tr.offsetTop+tr.clientHeight>div.scrollTop+div.clientHeight))
      div.scrollTop=tr.offsetTop-32
  },[c.target])
  const horizontal=(x:number)=>Math.max(0,x-scroller.current!.getBoundingClientRect().left+scroller.current!.scrollLeft-anchor.current!.offsetLeft)
  const coords=(x:number)=>horizontal(x)/unit
  const preview=(e:RP)=>{
    if(!line.current||!c.hover?.current||e.buttons||cancel.current||c.playing||!length||
      !(e.target as HTMLElement).closest('.track-body,.ticks'))return clearHover()
    const at=atFrame(coords(e.clientX),f.fps)
    if(at>=length)return clearHover()
    line.current.hidden=false
    line.current.style.left='calc(var(--head) + '+px(at)+'px)'
    c.hover.current(at)
  }
  // Build the snap points once per gesture. Dragging a large selection must
  // not repeatedly scan the whole selection for each neighbouring clip.
  const magnet=(ignore=new Set<string>(),head=true)=>{
    if(!snap)return (value:number)=>atFrame(value,f.fps)
    const options=[0,...f.markers.map(m=>m.at),...(head?[ms]:[])]
    for(const i of f.items)if(!ignore.has(i.id))options.push(i.start,endOf(i))
    options.sort((a,b)=>a-b)
    return (value:number)=>{
      let lo=0,hi=options.length
      while(lo<hi){
        const mid=(lo+hi)>>>1
        if(options[mid]<value)lo=mid+1
        else hi=mid
      }
      const a=options[lo-1]??-Infinity,b=options[lo]??Infinity
      const close=value-a<=b-value?a:b
      return Math.abs(close-value)*unit<9?close:atFrame(value,f.fps)
    }
  }
  useEffect(()=>{
    const el=scroller.current!,ticks=anchor.current!
    const watch=new ResizeObserver(()=>{if(el.isConnected&&el.clientWidth){resize(el.clientWidth);headWidth(ticks.offsetLeft)}})
    watch.observe(el);return ()=>watch.disconnect()
  },[])
  useEffect(()=>{
    const div=scroller.current
    if(!div||!c.playing)return
    if(ms*unit>div.scrollLeft+div.clientWidth-180||div.scrollLeft>ms*unit)div.scrollLeft=Math.max(0,ms*unit-40)
  },[ms,zoom,c.playing])
  const adjust=(next:number)=>{
    const el=scroller.current!
    const margin=limit(ms*unit-el.scrollLeft,0,el.clientWidth-158)
    const value=limit(next,.04,Math.min(960,13000000000/Math.max(1,length)))
    scale(value);requestAnimationFrame(()=>{el.scrollLeft=Math.max(0,ms*value/1000-margin)})
  }
  const marker=async()=>{
    const name=await ask({title:'添加标记',value:'标记 '+(f.markers.length+1),accept:'添加'})
    if(name)change(next=>{next.markers.push({at:ms,name:name.slice(0,128)})})
  }
  const follow=(onMove:(e:PointerEvent)=>void,onUp:(e?:PointerEvent)=>void)=>{
    cancel.current?.()
    const escape=(e:KeyboardEvent)=>{if(e.key==='Escape')up()}
    const up=(e?:Event)=>{
      window.removeEventListener('pointermove',onMove);window.removeEventListener('pointerup',up)
      window.removeEventListener('blur',up);window.removeEventListener('pointercancel',up)
      window.removeEventListener('keydown',escape)
      cancel.current=null
      onUp(e instanceof PointerEvent&&e.type==='pointerup'?e:undefined)
    }
    cancel.current=up
    window.addEventListener('pointermove',onMove);window.addEventListener('pointerup',up);window.addEventListener('blur',up)
    window.addEventListener('pointercancel',up);window.addEventListener('keydown',escape)
  }
  const selectArea=(e:RP)=>{
    e.preventDefault()
    c.play(false)
    const div=scroller.current!,rows=Array.from(div.querySelectorAll<HTMLElement>('.rail-row'))
    const vertical=(y:number)=>Math.max(0,y-div.getBoundingClientRect().top+div.scrollTop)
    const start=horizontal(e.clientX),top=vertical(e.clientY)
    const move=(ev:PointerEvent)=>{
      const end=horizontal(ev.clientX),bottom=vertical(ev.clientY)
      const a=Math.min(start,end),b=Math.max(start,end),y=Math.min(top,bottom),z=Math.max(top,bottom)
      markArea({left:a,top:y,width:b-a,height:z-y})
      const hits=rows.flatMap((tr,k)=>tr.offsetTop<z&&tr.offsetTop+tr.clientHeight>y?
        inWindow(all[k].list,a/unit,b/unit).map(i=>i.id):[])
      select(e.ctrlKey||e.metaKey?[...new Set([...sel,...hits])]:hits)
    }
    follow(move,ev=>{
      if(ev)move(ev);else select(sel)
      markArea(undefined)
    })
  }
  const seekBar=(e:RP)=>{
    if(e.button!==0||(e.target as HTMLElement).closest('button,.track-title,.lane-clip'))return
    const align=magnet(undefined,false)
    const move=(e:{clientX:number})=>seek(align(coords(e.clientX)))
    move(e);follow(move,()=>{})
  }
  const drag=(e:RP,i:Item,edge?:'left'|'right')=>{
    if(e.button!==0)return
    e.stopPropagation();e.preventDefault()
    if(e.altKey)return selectArea(e)
    const toggle=e.ctrlKey||e.metaKey||e.shiftKey
    if(toggle){select(sel.includes(i.id)?sel.filter(id=>id!==i.id):[...sel,i.id]);return}
    const many=!edge&&sel.includes(i.id)&&sel.length>1,ids=many?sel:[i.id]
    if(!many)pick(i)
    c.play(false)
    if(trackOf(f,i).locked)return
    const x=e.clientX,ignored=new Set(ids),align=magnet(ignored)
    const earliest=many?Math.min(...f.items.filter(v=>ignored.has(v.id)).map(v=>v.start)):i.start
    let moved=false,delta=0,dest=i.track
    const move=(ev:PointerEvent)=>{
      if(!moved&&Math.abs(ev.clientX-x)<3&&Math.abs(ev.clientY-e.clientY)<6)return
      moved=true
      const origin=edge==='right'?endOf(i):i.start,raw=(ev.clientX-x)/unit
      delta=align(origin+raw)-origin
      if(!edge&&snap){
        const end=align(endOf(i)+raw)-endOf(i)
        if(Math.abs(end-raw)<Math.abs(delta-raw))delta=end
      }
      delta=Math.max(delta,edge==='right'?1-i.length:-earliest)
      if(edge==='left')delta=Math.min(delta,i.length-1)
      const track=document.elementFromPoint(ev.clientX,ev.clientY)?.closest<HTMLElement>('[data-track]')?.dataset.track
      if(!edge&&!many&&track&&f.tracks.some(t=>t.id===track&&t.kind===lane(i)&&!t.locked))dest=track
      setGhost({ids,delta,dest,edge})
    }
    follow(move,ev=>{
      if(ev&&moved)move(ev)
      setGhost(undefined)
      if(!ev)return
      if(!moved){
        const at=limit(atFrame(coords(ev.clientX),f.fps),i.start,endOf(i)-1)
        seek(at);return
      }
      if(edge)change(next=>trimEdge(next,next.items.find(v=>v.id===i.id)!,edge,(edge==='left'?i.start:endOf(i))+delta,asset(i.asset)?.duration||86400000))
      else if(c.move(ids,delta,many?undefined:dest)){seek(i.start+delta);c.chooseRow(dest)}
    })
  }
  const closeGaps=()=>change(next=>{
    const t=next.tracks.find(t=>t.id===row)
    if(!t||t.locked)throw Error('请选择未锁定的轨道。')
    let at=0
    for(const i of ordered(next,t.id)){i.start=at;at=endOf(i)}
  })
  useEffect(()=>{
    c.dropTrack.current=(a,x,id,sound)=>{
      const t=f.tracks.find(row=>row.id===id)
      if(!t||(a.width&&!sound?'video':'audio')!==t.kind||t.locked)return toast('请放到同类的未锁定轨道。',true)
      c.insertMedia(a,magnet()(coords(x)),t.id,sound)
    }
    return ()=>{c.dropTrack.current=null}
  })
  return <section className="multi-track col" inert={disabled}>
    <div className="bar rail-tools">
      <div className="row small-gap">
        <div className="add-lane" onBlur={e=>{if(!e.currentTarget.contains(e.relatedTarget as Node))show(false)}}>
          <button className="btn small" onClick={()=>show(!menu)}><Plus/>轨道</button>
          {menu&&<div className="pop"><button onClick={()=>{c.addTrack('video');show(false)}}><Video/>视频轨</button><button onClick={()=>{c.addTrack('text');show(false)}}><Type/>文字轨</button>
            <button onClick={()=>{c.addTrack('audio');show(false)}}><AudioLines/>音频轨</button></div>}
        </div>
        <IconButton title="分割 Ctrl+B" disabled={!f.items.length} onClick={c.cut}><Scissors/></IconButton>
        <IconButton title="复制 Ctrl+C" disabled={!sel.length} onClick={()=>c.copy()}><Copy/></IconButton>
        <IconButton title="粘贴 Ctrl+V" onClick={()=>c.paste()}><Clipboard/></IconButton>
        <IconButton title="删除 Delete" disabled={!sel.length} onClick={()=>c.remove()}><Trash2/></IconButton>
        <IconButton title="波纹删除 Shift+Delete" disabled={!sel.length} onClick={()=>c.remove(true)}><Minus/></IconButton>
        <IconButton title="消除当前轨道间隙" onClick={closeGaps}><PanelRightClose/></IconButton>
        <i/>
        <IconButton title="自动吸附 S" active={snap} onClick={()=>snapping(!snap)}><Magnet/></IconButton>
        <IconButton title="添加标记 M" onClick={marker}><Flag/></IconButton>
        <IconButton title="录制旁白" onClick={record}><Mic/></IconButton>
      </div>
      <div className="row small-gap"><small className="rail-state">{ghost?(ghost.delta>=0?'+':'−')+formatTime(Math.abs(ghost.delta)):sel.length?'已选 '+sel.length+' 个片段':f.tracks.length+' 轨道'}</small>
        <IconButton title="全片总览" active={overview} onClick={()=>expand(!overview)}><MapIcon/></IconButton>
        <IconButton title="适应时间线" onClick={()=>adjust((viewport-185)*1000/Math.max(1000,length))}><Focus/></IconButton>
        <IconButton title="缩小时间线" onClick={()=>adjust(zoom/1.6)}><ZoomOut/></IconButton>
        <input aria-label="时间线缩放" type="range" min="-4" max="6.87" step=".01" value={Math.log(zoom)} onChange={e=>adjust(Math.exp(+e.target.value))}/>
        <IconButton title="放大时间线" onClick={()=>adjust(zoom*1.6)}><ZoomIn/></IconButton></div>
    </div>
    {overview&&<Overview viewport={[scroll/unit,Math.max(1,viewport-head)/unit]}/>}
    <div className="rail-scroll grow" ref={scroller} onPointerMove={preview}
      onPointerLeave={clearHover} onPointerDownCapture={clearHover} onPointerCancel={clearHover} onScroll={e=>left(e.currentTarget.scrollLeft)} onWheel={e=>{if(e.ctrlKey)adjust(zoom*(e.deltaY>0?.85:1.15))}}>
      <div aria-hidden="true" className="rail-spacer" style={{width:'calc(var(--head) + '+width+'px)'}}/>
      <div className="rail-inner" style={{left:origin,width:'calc(var(--head) + '+extent+'px)'}}>
        <div className="rail-ruler" onPointerDown={seekBar}>
          <div className="rail-corner">{f.fps} fps</div>
          <div className="ticks" style={{backgroundSize:interval*unit/10+'px 5px',backgroundPosition:-origin+'px bottom'}} ref={anchor}>
            {marks.map(n=>n*unit<=width&&<span key={n} style={{left:px(n)}}>{interval<1000?formatTime(n).slice(3):clock(n)}</span>)}
            {c.bands.map(b=><i key={b.key} className={'band rail-band '+b.state} data-state={b.state}
              title={formatTime(b.start)+' – '+formatTime(b.end)+' · '+states[b.state]}
              style={{left:px(b.start),width:Math.max(1,(b.end-b.start)*unit-1)}}/>)}
            {f.markers.map((m,k)=><button key={k} style={{left:px(m.at)}} title={m.name+' · 双击删除'} onClick={()=>seek(m.at)}
              onDoubleClick={()=>change(n=>n.markers.splice(k,1))}><Flag fill="currentColor"/></button>)}
          </div>
        </div>
        {visible.map(({t,list})=><div className={'rail-row '+t.kind+(t.locked?' locked':'')} key={t.id} data-track={t.id}>
          <RowInfo t={t}/>
          <div className={'track-body '+(t.id===row?'current ':'')+(ghost?.dest===t.id?'drop':'')}
            onPointerDown={e=>{
              if((e.altKey||e.shiftKey)&&e.button===0)return selectArea(e)
              pick();c.chooseRow(t.id);seekBar(e)
            }}>
            {list.map(i=>{
              const a=asset(i.asset),selected=selectedIds.has(i.id),motion=moving.has(i.id)?ghost:null
              const offset=motion&&motion.edge!=='right'?motion.delta:0
              const size=motion?.edge?(motion.edge==='right'?motion.delta:-motion.delta):0
              const pixels=Math.max(4,(i.length+size)*unit)
              // A single long clip can still be millions of pixels wide.
              // Quantize the extra strip to avoid requesting thumbnails on every scroll.
              const x=px(i.start+offset)
              const cut=limit(Math.floor(-x/512)*512,0,pixels-4)
              const stop=limit(Math.ceil((extent-x)/512)*512,cut+4,pixels)
              const missing=i.asset&&(!a||a.missing||a.trashed||i.sha!==a.sha)
              return <div key={i.id} data-clip={i.id} data-kind={i.kind} role="button" aria-label={i.name} aria-pressed={selected}
                onPointerDown={e=>drag(e,i)} onDoubleClick={()=>{pick(i,true);if(i.kind==='text')c.tab('文字')}}
                className={'lane-clip '+i.kind+(selected?' selected':'')+(t.hidden||missing?' disabled':'')+(motion?' dragging':'')}
                style={{left:x+cut,width:stop-cut,borderRadius:cut||stop<pixels?'0':undefined}} title={i.name+' · '+formatTime(i.length)}>
                {a&&!missing&&<Strip i={i} a={a} width={stop-cut} begin={i.length*cut/pixels} end={i.length*stop/pixels}/>}
                <span>{missing?'失效 · ':''}{i.freeze?'定格 ':i.reverse?'倒放 ':''}{i.kind==='text'?i.text:i.name}</span>
                {i.intro!=='cut'&&cut<Math.min(i.introMs*unit,pixels*.35)&&<i className="transition-flag" style={{width:Math.min(i.introMs*unit,pixels*.35)-cut}}/>}
                {i.keys.map(k=>k.at*unit>=cut&&k.at*unit<=stop&&<b key={k.at} className="key-tick" style={{left:k.at*unit-cut}}/>)}
                {!t.locked&&pixels>14&&<>
                  {!cut&&<em className="clip-edge l" onPointerDown={e=>drag(e,i,'left')}/>}
                  {stop===pixels&&<em className="clip-edge r" onPointerDown={e=>drag(e,i,'right')}/>}
                </>}
              </div>
            })}
          </div>
        </div>)}
        <div className="hover-needle" ref={line} hidden aria-hidden="true"/>
        <div ref={playhead} className="needle" style={{display:px(displayed)>extent||px(displayed)<0?'none':undefined,left:'calc(var(--head) + '+px(displayed)+'px)'}}/>
        {marquee&&<div className="rail-marquee" style={{...marquee,left:'calc(var(--head) + '+(marquee.left-origin)+'px)'}}/>}
      </div>
    </div>
  </section>
}
