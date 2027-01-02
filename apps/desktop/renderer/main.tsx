import {useCallback,useEffect,useLayoutEffect,useRef,useState,type CSSProperties} from 'react'
import {createRoot} from 'react-dom/client'
import {AlertCircle,Check,CheckCircle2,ChevronRight,Dock as DockIcon,FolderOpen,LayoutGrid,Maximize2,
  Minus,PanelTop,RefreshCw,Square,SquareStack,SunMoon,X} from 'lucide-react'
import {DesktopIcons,Dock,icons,PopupMenu,popupAt,WindowSwitcher,type DesktopItem,type Popup} from './desktop'
import {tools,useDesktopOptions} from './desktop-options'
import {DesktopFrame,newFrame,type WindowState} from './window-frame'
import {Checkbox,api,call,useWindowKeydown,IconButton,labels,running,Spinner,Studio,triggerDialog,type AppName,type Asset,type Context,type Data,
  type DesktopMethod,type Dialog,type Environment,type Input,type Job,type SettingsTab,type EditPoint} from './common'
import type {Start} from './studio/cut'
import {Library} from './library'
import {Download,Tasks} from './download'
import {Chat} from './chat'
import {ProductionHome,ProductionWindow,type Launch} from './production'
import {Editor} from './editor'
import {Settings} from './settings'
import {isPicture} from '../../../packages/studio/model'
import {flushStudio,unsaved} from './studio/saving'
import {Workbench} from './studio/workbench'
import {Projects} from './studio/projects'
import {Batch,Analyze} from './studio/automation'
import {readCatalog} from './catalog'
import './style.css'
import './studio/studio.css'
import './production.css'
import './desktop.css'

// The software WebKit compositor otherwise paints the detailed SVG behind
// every changing video frame. Keep one static surface, never upscale it.
function Wallpaper(){
  const layer=useRef<HTMLCanvasElement>(null)
  useEffect(()=>{
    const canvas=layer.current!
    const image=new Image(1920,1200)
    const fits=matchMedia('(max-width: 1920px) and (max-height: 1200px) and (max-resolution: 1dppx)')
    const paint=()=>{
      canvas.hidden=true
      if(!fits.matches||!image.naturalWidth){canvas.width=0;return}
      canvas.width=image.width;canvas.height=image.height
      const ctx=canvas.getContext('2d',{alpha:false})
      if(!ctx)return
      ctx.drawImage(image,0,0,canvas.width,canvas.height)
      canvas.hidden=false
    }
    image.onload=paint
    image.src='wallpaper.svg'
    fits.addEventListener('change',paint)
    return ()=>{image.onload=null;fits.removeEventListener('change',paint)}
  },[])
  return <div className="wallpaper" aria-hidden="true"><canvas hidden ref={layer}/></div>
}

function Desk(){
  const [state,setState]=useState<Data>()
  const [status,setStatus]=useState('正在启动桌面')
  const [fault,setFault]=useState('')
  const [windows,setWindows]=useState<WindowState[]>([])
  const [menu,setMenu]=useState<'brand'|'windows'|Popup>()
  const [selected,select]=useState<DesktopItem>()
  const [desktopVisible,showDesktop]=useState(false)
  const [bounds,setBounds]=useState({width:innerWidth,height:innerHeight})
  const [timed,setTimed]=useState(new Date())
  const [notice,setNotice]=useState<{text:string;bad?:boolean}>()
  const [qr,setQr]=useState<Context['qr']>()
  const [importing,setImporting]=useState(false)
  const [dialog,setDialog]=useState<(Dialog&{finish:(s?:string)=>void})>()
  const [tab,setTab]=useState<SettingsTab>('general')
  const [library,setLibrary]=useState<{asset?:string;kind?:Asset['kind'];seq:number}>({seq:0})
  const [editor,setEditor]=useState<{asset?:string;seq:number;review?:Job}>({seq:0})
  const [cut,setCut]=useState<Start>({seq:0})
  const [insight,setInsight]=useState<{id?:string;region?:{start:number;end:number};seq:number}>({seq:0})
  const [bulk,setBulk]=useState<{ids?:string[];seq:number}>({seq:0})
  const [production,setProduction]=useState<Launch>({seq:0})
  const [jobId,setJobId]=useState<string>()
  const [auto,setAuto]=useState('')
  const area=useRef<HTMLDivElement>(null)
  const refreshed=useRef(0),alertTimer=useRef<number>(0),refreshTimer=useRef<number>(0)
  const front=windows.findLast(w=>!w.min)
  const showing=!!front&&desktopVisible
  const app=showing?'':front?.name||''
  const lib=state?.lib
  const jobs=lib?.jobs.filter(running)||[]
  const [launchRequest,requestLaunch]=useState(0)
  const importingBlocked=!!state?.problem||!!state?.env.busy||jobs.some(j=>['backup','scan','migration','pack','unpack'].includes(j.kind))
  const project=lib?.projects.find(p=>p.id===state?.prefs.lastProject)?.id||''
  const patch=(p:Partial<Data>)=>setState(s=>s&&({...s,...p}))
  const toast=useCallback((text:string,bad=false)=>{
    clearTimeout(alertTimer.current);setNotice({text,bad})
    alertTimer.current=window.setTimeout(()=>setNotice(undefined),bad?5800:3200)
  },[])
  const act:Context['act']=useCallback(async(method:DesktopMethod,args?:Input,done?:string)=>{
    try{
      const result=await call(method,args)
      if(done)toast(done)
      return result
    }catch(e){toast((e as Error).message,true)}
  },[toast])
  const desktop=useDesktopOptions(state?.prefs,act)
  const {options,flush:flushDesktop}=desktop
  const latest=useRef<Data['lib']>(undefined)
  latest.current=lib
  const refresh=useCallback(async()=>{
    const request=++refreshed.current
    try{
      const base=latest.current
      const info=await call<Data>('snapshot',{token:base?.next?undefined:base?.token})
      const delta=info.lib?.delta
      if(base&&info.lib&&delta&&delta.from===base.token){
        const changed=new Set([...delta.removed,...delta.changed.map(c=>c.asset.id)])
        const rows=changed.size?base.assets.filter(a=>!changed.has(a.id)):base.assets
        for(const change of delta.changed)rows.splice(change.index,0,change.asset)
        info.lib.assets=rows
        // Any project membership change also advances the asset token.
        // A job-progress refresh can therefore keep the loaded member lists.
        if(base.token===info.lib.token&&!base.next&&info.lib.next?.members){
          const links=new Map(base.projects.map(p=>[p.id,p.assets]))
          if(info.lib.projects.every(p=>p.count===(links.get(p.id)?.length??0))){
            for(const p of info.lib.projects)p.assets=links.get(p.id)??[]
            delete info.lib.next
          }
        }
        delete info.lib.delta
      }
      if(info.lib?.next&&base&&!base.next&&base.id===info.lib.id){
        const completed=await readCatalog(info.lib,()=>request!==refreshed.current)
        if(request!==refreshed.current)return
        if(!completed){clearTimeout(refreshTimer.current);refreshTimer.current=window.setTimeout(refresh,150);return}
        Object.assign(info.lib,completed)
      }
      if(request===refreshed.current){
        // A transient read failure must not dispose an unsaved timeline.
        setState(old=>!info.lib&&info.problem&&old?.lib&&old.lib.id===info.prefs.workspaceId?{...info,lib:old.lib}:info)
        setFault('')
      }
    }catch(e){if(request===refreshed.current)setFault((e as Error).message)}
  },[])
  useEffect(()=>{
    if(!lib?.next||state?.problem)return
    let gone=false
    void readCatalog(lib,()=>gone).then(done=>{
      if(gone)return
      if(!done){
        clearTimeout(refreshTimer.current)
        refreshTimer.current=window.setTimeout(refresh,150)
        return
      }
      setState(s=>s?.lib?.next===lib.next&&s?.lib?{...s,lib:{...s.lib,...done}}:s)
    }).catch(e=>{if(!gone)setFault((e as Error).message)})
    return ()=>{gone=true}
  },[lib?.next,state?.problem,refresh])
  const opener=useRef<HTMLElement|null>(null)
  const blocked=!!dialog||importing
  const ask=(d:Dialog)=>new Promise<string|undefined>(finish=>{
    opener.current=document.activeElement instanceof HTMLElement?document.activeElement:null
    setMenu(undefined)
    setDialog({...d,finish})
  })
  useLayoutEffect(()=>{
    if(blocked)return
    opener.current?.focus({preventScroll:true})
    opener.current=null
  },[blocked])
  const open=useCallback((name:AppName)=>{
    setMenu(undefined)
    select(undefined)
    showDesktop(false)
    const areaEl=area.current
    if(!areaEl)return
    setWindows(list=>{
      const found=list.find(w=>w.name===name)
      if(found&&!found.min&&found===list.at(-1))return list
      if(found)return [...list.filter(w=>w!==found),{...found,min:false}]
      return [...list,newFrame(name,list.length,areaEl)]
    })
  },[])
  const settings=(v:SettingsTab='general')=>{setTab(v);open('settings')}
  const produce=(id?:string,brief?:string,ids?:string[],resume?:EditPoint)=>{
    setProduction(old=>({seq:old.seq+1,id,brief,ids,resume}));open('produce')
  }
  const task=(j:Job)=>{setJobId(j.id);open('tasks')}
  const view=(a?:Asset,kind?:Asset['kind'])=>{
    setLibrary(prev=>({asset:a?.id,kind:a?.kind||kind,seq:prev.seq+1}));open('library')
  }
  const film=(id?:string,asset?:Asset,focus?:EditPoint)=>{setCut(prev=>({id,add:asset?.id,seq:prev.seq+1,focus}));open('studio')}
  const analyze=(id?:string,region?:{start:number;end:number})=>{setInsight(s=>({id,region,seq:s.seq+1}));open('analyze')}
  const batch=(ids?:string[])=>{setBulk(s=>({ids,seq:s.seq+1}));open('batch')}
  const edit=(a:Asset,review?:Job)=>{
    if(a.missing||a.trashed)return toast('请先在素材库中恢复或重新定位此文件。',true)
    if(isPicture(a.file)||!a.width||a.kind==='clip'&&!a.clip)return film(undefined,a)
    const raw=a.clip?lib?.assets.find(x=>x.id===a.clip!.source):a
    if(!raw||raw.kind!=='raw'||!raw.width||raw.trashed||raw.missing||a.clip&&raw.sha!==a.clip.sourceHash)
      return toast('未找到匹配的可剪辑原片，请先恢复原片或导入视频。',true)
    if(review?.resume?.project&&lib?.projects.some(p=>p.id===review.project))selectProject(review.resume.project)
    setEditor(old=>({asset:a.id,seq:old.seq+1,review}));open('editor')
  }
  const openLocal=async(toEditor=false)=>{
    const added=await act<Job[]>('import',{project})
    if(!added?.length)return
    if(toEditor)setAuto(added[0].id)
    else toast('已加入 '+added.length+' 个本地文件，进度可在任务中查看。')
  }
  const workspace=async(op?:string)=>{
    if(lib&&op==='reopen'&&state?.problem){
      const result=await act<Data>('workspace',{op})
      if(result?.lib?.id===lib.id){
        refreshed.current++
        setState(result)
        toast('已重新连接工作区')
      }
      return
    }
    const fromSaved=op==='upgradeSaved'&&!!state?.legacyFormat&&!lib
    const upgrade=op==='upgrade'||fromSaved
    const choice=upgrade?await ask({
      title:'导入旧版工作区副本',
      description:(fromSaved?`将复制 ${state.prefs.workspace}。请先关闭旧版，再选择原目录之外的位置。`:'请先关闭旧版，再依次选择旧工作区（格式 2 或 3）和新副本的上级目录。')+'校验通过后会打开新副本，原目录保持不变。旧任务仅作记录，旧授权全部失效。',
      option:'包含本机保存的只读会话文本',accept:fromSaved?'选择保存位置':'选择旧工作区'
    }):undefined
    if(upgrade&&!choice)return
    if(!upgrade&&lib&&!await ask({title:'切换工作区',description:'当前打开的窗口将关闭。请先保存未导出的选段。',accept:'继续'}))return
    if(!await flushStudio()){open('studio');toast('请先结束录音或保存工程，然后再切换工作区。',true);return}
    if(upgrade)setImporting(true)
    const result=await act<Data&{upgrade?:{report:string;warnings:number;stats:{assets:number;films:number;chats:number}}}>('workspace',{op:upgrade?'upgrade':op,fromSaved,withChat:choice==='checked'}).finally(()=>setImporting(false))
    if(result?.lib){
      refreshed.current++
      showDesktop(false);select(undefined);setWindows([]);setProduction({seq:0});setState(result);setEditor({seq:0});setCut({seq:0});setBulk({seq:0});setInsight({seq:0});setLibrary({seq:0});setAuto('');setJobId(undefined)
      const u=result.upgrade
      if(u)void ask({title:'已打开新版副本',description:`已核验 ${u.stats.assets} 个素材和 ${u.stats.films} 个工程，导入 ${u.stats.chats} 条旧会话。有 ${u.warnings} 项提示。报告保存在 ${u.report}`,accept:'知道了'})
      else toast('已打开工作区')
    }
  }
  useEffect(()=>{
    if(!lib||importingBlocked)return
    void act<Job[]>('openPending').then(jobs=>{if(jobs?.length)setAuto(jobs[0].id)})
  },[launchRequest,lib?.id,importingBlocked,act])
  useEffect(()=>{
    if(!auto||!lib)return
    const j=lib.jobs.find(t=>t.id===auto)
    if(!j||running(j))return
    const a=lib.assets.find(x=>x.id===j.asset)
    if(a){setAuto('');edit(a)}
    else if(j.state!=='done'){setAuto('');toast(j.message||j.stage,true)}
  },[auto,lib])
  useEffect(()=>{
    const unlisten=api.listen(({event,data})=>{
      if(event==='prepare-exit'){
        if(document.activeElement instanceof HTMLElement)document.activeElement.blur()
        document.body.inert=true
        void Promise.all([flushStudio(),flushDesktop()]).then(([ok])=>call('window.flushed',{token:data,ok})).catch(()=>{document.body.inert=false})
      }else if(event==='resume'){document.body.inert=false}
      else if(event==='runtime'){setStatus((data as Environment).busy||'正在连接素材库');patch({env:data})}
      else if(event==='prefs')patch({prefs:data})
      else if(event==='models')patch({models:data})
      else if(event==='qr')setQr(old=>data?{...old,...data}:undefined)
      else if(event==='maximized')patch({maximized:data})
      else if(event==='chat')patch({chat:data})
      else if(event==='warning')toast(data,true)
      else if(event==='refresh'){
        clearTimeout(refreshTimer.current);refreshTimer.current=window.setTimeout(refresh,80)
      }else if(event==='production'&&['review','done','failed'].includes(data?.state)){
        const label=data.state==='review'?'审片已就绪':data.state==='done'?'成片已交付':'制作需要处理'
        toast(data.name+' · '+label,data.state==='failed')
      }else if(event==='opened')requestLaunch(n=>n+1)
      else if(event==='job'){
        const job=data as Job
        setState(s=>{
          if(!s?.lib)return s
          const list=[...s.lib.jobs],idx=list.findIndex(v=>v.id===job.id)
          if(idx===-1)list.unshift(job);else list[idx]=job
          return {...s,lib:{...s.lib,jobs:list}}
        })
        if(job.state==='error')toast(job.name.slice(0,30)+' · '+job.message,true)
        if(!job.workflow&&job.state==='done'&&['export','download','migration','backup','scan','render','pack','unpack'].includes(job.kind))toast(job.message||job.name+' · 已完成')
      }
    })
    const time=setInterval(()=>setTimed(new Date()),10000)
    void refresh()
    return ()=>{unlisten();clearInterval(time)}
  },[open,refresh,toast,flushDesktop])
  useEffect(()=>{
    const box=area.current
    if(!box)return
    const observer=new ResizeObserver(()=>{
      setBounds({width:box.clientWidth,height:box.clientHeight})
    })
    observer.observe(box)
    return ()=>observer.disconnect()
  },[])
  useEffect(()=>{
    if(!state)return
    document.documentElement.dataset.theme=state.prefs.theme
  },[state?.prefs.theme])
  useWindowKeydown(e=>{
    if(e.defaultPrevented||e.isComposing)return
    if(dialog){
      if(e.key==='Escape'){e.preventDefault();dialog.finish();setDialog(undefined)}
      return
    }
    if(e.key==='Escape'&&selected){select(undefined);return}
    if(e.key==='Escape'&&showing){showDesktop(false);return}
    if(!e.ctrlKey&&!e.metaKey||importing)return
    if(e.altKey&&e.code==='KeyD'&&state){e.preventDefault();if(!e.repeat)toggleDock();return}
    if(e.altKey||e.shiftKey)return
    if(e.key==='q'){e.preventDefault();os('close')}
    if(e.key===','){e.preventDefault();settings()}
    if(e.key==='o'&&lib){e.preventDefault();void openLocal(true)}
    if(e.key==='j'&&lib){e.preventDefault();open('tasks')}
    if(e.key==='m'&&app){e.preventDefault();if(!e.repeat)minimize(app)}
    if(e.key==='w'&&app){
      e.preventDefault()
      if(!e.repeat&&!document.querySelector('.focused .shade,.focused [role=dialog]'))void close(app)
    }
    if(/^[1-8]$/.test(e.key)&&lib){e.preventDefault();open(tools[Number(e.key)-1])}
  })
  useEffect(()=>{
    if(!menu)return
    const hide=()=>setMenu(undefined)
    const escape=(e:KeyboardEvent)=>{
      if(e.key!=='Escape')return
      e.preventDefault()
      e.stopImmediatePropagation()
      const selector=typeof menu==='string'?'.menu-zone>button[aria-expanded=true]':
        menu.source==='dock'?menu.item?'[data-app="'+menu.item+'"]':'.dock-divider':
        menu.item?'[data-shortcut="'+menu.item+'"]':'.desktop-link'
      document.querySelector<HTMLElement>(selector)?.focus({preventScroll:true})
      hide()
    }
    window.addEventListener('blur',hide)
    window.addEventListener('resize',hide)
    window.addEventListener('keydown',escape,true)
    return ()=>{
      window.removeEventListener('blur',hide)
      window.removeEventListener('resize',hide)
      window.removeEventListener('keydown',escape,true)
    }
  },[menu])
  const change=(name:AppName,p:Partial<WindowState>)=>setWindows(list=>list.map(w=>w.name===name?{...w,...p}:w))
  const close=async(name:AppName)=>{
    if(name==='studio'){
      if(!await flushStudio()&&!await ask({title:'仍有内容未保存',description:unsaved,accept:'放弃并关闭',danger:true}))return
      setCut({seq:0})
    }
    if(name==='produce')setProduction({seq:0})
    if(name==='batch')setBulk({seq:0})
    if(name==='analyze')setInsight({seq:0})
    setWindows(list=>list.filter(w=>w.name!==name))
  }
  const toggleDesktop=()=>{
    setMenu(undefined)
    select(undefined)
    showDesktop(!!front&&!showing)
  }
  const minimize=(name:AppName)=>change(name,{min:true})
  const toggleDock=()=>desktop.change({dockAutoHide:!options.dockAutoHide})
  const os=(action:string)=>void act('window',{action})
  const selectProject=(lastProject:string)=>void act('prefs',{lastProject})
  const contents=(name:AppName)=>{
    switch(name){
      case 'produce':return <ProductionWindow start={production}/>
      case 'studio':return <Workbench start={cut}/>
      case 'projects':return <Projects/>
      case 'analyze':return <Analyze start={insight}/>
      case 'batch':return <Batch start={bulk}/>
      case 'library':return <Library start={library}/>
      case 'download':return <Download/>
      case 'editor':return <Editor key={editor.seq} selected={editor.asset} review={editor.review}/>
      case 'agent':return <Chat/>
      case 'tasks':return <Tasks target={jobId}/>
      case 'settings':return <Settings tab={tab} onTab={setTab}/>
    }
  }
  const dismiss=(v?:string)=>{dialog?.finish(v);setDialog(undefined)}
  const popup=typeof menu==='object'?menu:undefined
  const item=popup?.item
  const target=windows.find(w=>w.name===item)
  const opened=windows.map(w=>w.name)
  const dockStyle={
    '--preferred-size':options.dockSize+'px','--magnify':options.dockMagnification/100,
    '--dock-count':options.dockOrder.length+1+Number(opened.includes('tasks'))
  } as CSSProperties
  const showLabel=showing?'恢复窗口':'显示桌面'
  return <Studio.Provider value={{desktop,data:state!,lib:lib!,app,project,selectProject,open,view,edit,film,analyze,batch,settings,produce,task,toast,act,ask,refresh,qr,openLocal,workspace}}>
    <main className="desktop" data-dock={options.dockPosition} data-autohide={options.dockAutoHide} style={dockStyle}
      onPointerDownCapture={e=>{
        const el=e.target as Element
        if(menu&&el!==area.current&&!el.closest('.menu-zone,.desktop-pop'))setMenu(undefined)
        if(selected&&!el.closest('[data-item=desktop],.desktop-pop')&&el!==area.current)select(undefined)
      }}>
      <Wallpaper/>
      <div className="topbar" inert={blocked} onDoubleClick={e=>{if(!(e.target as HTMLElement).closest('button'))os('maximize')}}>
        <div className="menu-zone">
          <button className="brand" aria-expanded={menu==='brand'} onClick={()=>setMenu(menu==='brand'?undefined:'brand')}><img src="icon.png"/>棠剪</button>
          {menu==='brand'&&<PopupMenu className="top-menu" dismiss={()=>setMenu(undefined)}>
            <strong>棠剪 · 视频工作台 <small>v{state?.version}</small></strong>
            <button disabled={!lib} onClick={()=>void openLocal(true)}><FolderOpen/>打开本地文件 <kbd>Ctrl O</kbd></button>
            <button onClick={()=>settings('runtime')} disabled={!state}><RefreshCw/>运行环境</button>
            <button onClick={()=>settings('storage')} disabled={!state}><SquareStack/>工作区与备份</button>
            <hr/>
            <button onClick={()=>settings('desktop')} disabled={!state}><DockIcon/>桌面与程序坞</button>
            <button onClick={toggleDesktop} disabled={!front}><PanelTop/>{showLabel}</button>
            <button onClick={()=>os('close')}><X/>关闭棠剪 <kbd>Ctrl Q</kbd></button>
            {api.native&&lib&&<button onClick={async()=>{
              if(await ask({title:'停止后台任务并退出',description:'中断本工作区的制作和下载。下次打开后可检查并继续制作。只关闭窗口可让任务在后台继续。',danger:true,accept:'停止并退出'}))os('interrupt')
            }}><AlertCircle/>停止后台任务并退出</button>}
          </PopupMenu>}
        </div>
        <button className="desktop-link" title={showLabel} aria-pressed={showing} onClick={toggleDesktop}><LayoutGrid/>{showing?'恢复窗口':'桌面'}</button>
        <div className="menu-zone">
          <button aria-expanded={menu==='windows'} onClick={()=>setMenu(menu==='windows'?undefined:'windows')}>窗口</button>
          {menu==='windows'&&<PopupMenu className="top-menu window-menu" dismiss={()=>setMenu(undefined)}>
            <button disabled={!app} onClick={()=>app&&minimize(app)}><Minus/>最小化<kbd>Ctrl M</kbd></button>
            <button disabled={!app} onClick={()=>app&&change(app,{max:!front?.max})}><Maximize2/>{front?.max?'还原':'填充'}</button>
            <button disabled={!app} onClick={()=>app&&close(app)}><X/>关闭窗口<kbd>Ctrl W</kbd></button>
            <hr/><button disabled={!front} onClick={toggleDesktop}><PanelTop/>{showLabel}</button>
            {windows.length>0&&<hr/>}
            {windows.map(w=>{
              const Icon=icons[w.name]
              return <button key={w.name} onClick={()=>open(w.name)}><Icon/>{labels[w.name]}
                {app===w.name?<Check className="spacer"/>:w.min?<small className="spacer">已最小化</small>:null}</button>
            })}
          </PopupMenu>}
        </div>
        <button disabled={!lib} onClick={()=>open('produce')}>制作中心</button>
        <button disabled={!lib} onClick={()=>open('tasks')}>任务{jobs.length>0&&<b className="count">{jobs.length}</b>}</button>
        <button disabled={!state} onClick={()=>settings()}>设置</button>
        <span className="drag-os" data-tauri-drag-region="true"/>
        {lib&&(fault||lib.next)&&!state?.problem&&<button className={fault?'reconnect-top':'running-top'} title={fault||'同步素材摘要和项目成员'}
          disabled={!fault} onClick={refresh}>{fault?<><AlertCircle/>素材同步失败 · 重试</>:<><Spinner/>正在载入 {lib.totals.all} 项素材</>}</button>}
        {lib&&state?.problem?<button className="reconnect-top" aria-label="重新连接工作区" title={state.problem}
          onClick={()=>workspace('reopen')}><AlertCircle/>工作区已断开 · 重新连接</button>:
          jobs.length>0&&<button className="running-top" onClick={()=>open('tasks')}><Spinner/>{jobs[0].stage} {jobs[0].progress}%</button>}
        <button className="runtime-top" disabled={!state} onClick={()=>settings('runtime')} title="运行环境"><i className={state?.env.health.some(h=>h.state==='error')?'bad':''}/>{state?.env.busy||'运行环境'}</button>
        <button className="system-toggle" disabled={!state} title="切换外观" onClick={()=>void act('prefs',{theme:document.documentElement.matches('[data-theme=dark]')||state?.prefs.theme==='system'&&matchMedia('(prefers-color-scheme:dark)').matches?'light':'dark'})}><SunMoon/></button>
        <time>{timed.toLocaleDateString('zh-CN',{month:'short',day:'numeric',weekday:'short'})}　{timed.toLocaleTimeString('zh-CN',{hour:'2-digit',minute:'2-digit',hour12:false})}</time>
        <div className="os-controls">
          <IconButton title="最小化棠剪" onClick={()=>os('minimize')}><Minus/></IconButton>
          <IconButton title={state?.maximized?'还原棠剪':'最大化棠剪'} onClick={()=>os('maximize')}>{state?.maximized?<SquareStack/>:<Square/>}</IconButton>
          <IconButton title="退出棠剪" onClick={()=>os('close')}><X/></IconButton>
        </div>
      </div>
      <div className="window-area" ref={area} inert={blocked}
        onClick={e=>{
          if(e.target!==e.currentTarget)return
          if(menu)setMenu(undefined)
          else if(selected)select(undefined)
          else if(front&&options.wallpaperClick)toggleDesktop()
        }}
        onContextMenu={e=>{if(state&&e.target===e.currentTarget){select(undefined);setMenu(popupAt(e,'desktop'))}}}>
        {lib&&<div key={lib.id} className="desktop-items">
          <div hidden={!!app||!options.desktopComposer}><ProductionHome/></div>
          <DesktopIcons selected={selected} select={select} showMenu={setMenu}/>
        </div>}
        {!lib&&<div className="welcome">
          <img src="icon.png"/><h1>棠剪</h1>
          {!state&&!fault?<><p><Spinner/> {status}</p><p>正在连接本地视频引擎</p></>:state?.legacyFormat?
            <><h2>发现旧版工作区</h2>
              <p>此工作区使用格式 {state.legacyFormat}。导入副本后，原目录保持不变。</p>
              <button className="btn primary" disabled={importing} onClick={()=>workspace('upgradeSaved')}>导入旧版副本<ChevronRight/></button>
              <button className="btn" disabled={importing} onClick={()=>workspace()}>选择其他文件夹</button>
              <small>{state.prefs.workspace}</small></>:state?
            <><h2>{state.problem?'工作区暂不可用':'选一个素材工作区'}</h2><p>{state.problem||'原片和处理好的片段分别存入两个文件夹，所有项目共享。'}</p>
              <button className="btn primary" onClick={()=>workspace(state.problem?'reopen':'suggested')}>{state.problem?'重新连接':'使用默认位置'}<ChevronRight/></button>
              <button className="btn" onClick={()=>workspace()}>选择文件夹</button>
              <button className="link" onClick={()=>workspace('upgrade')}>导入旧版副本</button>
              <small>{state.prefs.workspace||state.suggested}</small></>:
            <><p>{fault}</p><button className="btn" onClick={refresh}>重新连接</button></>}
        </div>}
        {state&&windows.filter(w=>lib||w.name==='settings').map(w=><DesktopFrame key={w.name} state={showing?{...w,min:true}:w} bounds={bounds} active={w.name===app}
          update={p=>change(w.name,p)} close={()=>close(w.name)} focus={()=>open(w.name)}>{contents(w.name)}</DesktopFrame>)}
      </div>
      <Dock opened={opened} blocked={blocked} minimize={minimize} menu={popup?.source==='dock'} showMenu={setMenu}/>
      <WindowSwitcher opened={opened} blocked={!!menu||blocked}/>
      {popup&&<PopupMenu at={popup} dismiss={()=>setMenu(undefined)}>
        {item&&<>
          <button disabled={!lib&&item!=='settings'} onClick={()=>item==='raw'||item==='clip'?view(undefined,item):open(item)}>
            <FolderOpen/>{target?(target.min||showing?'恢复窗口':'置于前台'):'打开'}
          </button>
          {target&&!target.min&&!showing&&<button onClick={()=>minimize(target.name)}><Minus/>最小化窗口</button>}
          {target&&<button onClick={()=>close(target.name)}><X/>关闭窗口</button>}
          <hr/>
        </>}
        {popup.source==='dock'?<button onClick={toggleDock}><PanelTop/>{options.dockAutoHide?'关闭自动隐藏':'开启自动隐藏'}<kbd>Ctrl Alt D</kbd></button>:
          <button onClick={()=>desktop.change({desktopComposer:!options.desktopComposer})}><LayoutGrid/>{options.desktopComposer?'隐藏':'显示'}「制作新视频」</button>}
        <button onClick={()=>settings('desktop')}><DockIcon/>桌面与程序坞设置…</button>
      </PopupMenu>}
      {notice&&<button role="status" inert={blocked} className={'toast '+(notice.bad?'bad':'')} onClick={()=>setNotice(undefined)}>{notice.bad?<AlertCircle/>:<CheckCircle2/>}<span>{notice.text}</span><X/></button>}
      {importing&&<div className="shade"><div className="modal" role="status"><h2>正在导入副本</h2><p>正在复制素材并逐项校验，请保持工作盘连接。原目录会保留。</p></div></div>}
      {dialog&&<div className="shade" onPointerDown={e=>{if(e.target===e.currentTarget)dismiss()}}>
        <div className="modal" role="dialog" aria-modal="true" aria-label={dialog.title} onKeyDown={e=>{
          if(e.key!=='Tab'&&e.code!=='Tab')return
          const items=e.currentTarget.querySelectorAll<HTMLElement>('input:enabled,button:enabled')
          const first=items[0],last=items[items.length-1]
          if(document.activeElement===(e.shiftKey?first:last)){
            e.preventDefault()
            ;(e.shiftKey?last:first).focus()
          }
        }}>
          <h2>{dialog.title}</h2>{dialog.description&&<p>{dialog.description}</p>}
          {dialog.option&&<label className="row"><Checkbox checked={!!dialog.checked} change={checked=>setDialog({...dialog,checked})}/>{dialog.option}</label>}
          {dialog.value!==undefined&&<input value={dialog.value} aria-label={dialog.title} autoFocus onChange={e=>setDialog({...dialog,value:e.target.value})} onKeyDown={e=>triggerDialog(e,()=>dismiss(dialog.value?.trim()))}/>}
          <footer className="row end"><button autoFocus={dialog.value===undefined&&dialog.danger} className="btn" onClick={()=>dismiss()}>取消</button>
            <button autoFocus={dialog.value===undefined&&!dialog.danger} className={'btn '+(dialog.danger?'danger':'primary')} disabled={dialog.value!==undefined&&!dialog.value.trim()} onClick={()=>dismiss(dialog.checked?'checked':dialog.value===undefined?'yes':dialog.value.trim())}>{dialog.accept||'确认'}</button></footer>
        </div>
      </div>}
    </main>
  </Studio.Provider>
}
createRoot(document.getElementById('root')!).render(<Desk/>)
