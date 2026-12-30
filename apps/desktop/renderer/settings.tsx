import {useEffect,useState} from 'react'
import {LocalModels} from './local-models'
import {flushStudio} from './studio/saving'
import {Activity,AlertCircle,Archive,Boxes,CheckCircle2,ChevronDown,CloudDownload,Database,Folder,FolderOpen,
  HardDrive,History,Lock,MonitorCog,Plug,Plus,QrCode,RefreshCw,RotateCcw,Scan,ShieldCheck,SlidersHorizontal,Trash2,UserRound} from 'lucide-react'
import {bytes,Choice,desk,Notice,Section,Select,Spinner,call,type DesktopMethod,type SettingsTab,type Health,type AISettings,type Input,type Part} from './common'

const panels=[['general','通用',SlidersHorizontal],['runtime','运行环境',MonitorCog],['local','本地模型',Database],['model','模型服务',Boxes],['platform','平台接入',Plug],['storage','工作区与备份',HardDrive]] as const
const privateParts:Part[]=['python','media','base','bili']
const help:Record<Health['part'],string>={
  node:'应用运行环境。',pi:'对话与工具调用。',engine:'负责视频任务、工程和模型会话。关闭窗口后，已提交的制作可以继续。',
  python:'为采集插件提供私有环境，无需配置系统 Python。',
  media:'用于缩略图、波形、音视频合并、兼容预览和剪辑导出。',
  base:'链接识别和公开作品下载。站点登录或限流错误无需重装。',
  bili:'提供 B 站关键词、热门、排行榜、UP 主和详情查询。',
  disk:'存放原片、个人片段、索引和项目引用。工作区未连接时可重新选择。'
}
const titleOf=(k:string)=>panels.find(([key])=>key===k)![1]
function PreferenceToggle({id,children}:{id:'shortcuts'|'confirmAI';children:string}){
  const {data,act}=desk()
  const enabled=data.prefs[id]??(id==='shortcuts')
  const [value,setValue]=useState(enabled)
  const [busy,saving]=useState(false)
  useEffect(()=>setValue(enabled),[enabled])
  const update=async(checked:boolean)=>{
    setValue(checked)
    saving(true)
    const result=await act('prefs',{[id]:checked})
    setValue(result?.[id]??enabled)
    saving(false)
  }
  return <label className="row option"><input type="checkbox" disabled={busy} checked={value} onChange={e=>update(e.target.checked)}/>{children}</label>
}
function General(){
  const {data,lib,act,settings,workspace}=desk()
  return <>
    <section className="app-summary row">
      <img src="icon.png"/><div className="grow"><h2>棠剪</h2><p>视频工作台 · Ubuntu 个人版 {data.version}</p></div>
      <button className="btn" onClick={()=>settings('runtime')}><Activity/>运行环境</button>
    </section>
    <Section name="桌面外观">
      <div className="bar wrap"><div><h4>外观模式</h4><p>应用到桌面与所有功能窗口</p></div>
        <Choice value={data.prefs.theme} change={theme=>act('prefs',{theme})} label="外观" items={[['system','跟随系统'],['light','浅色'],['dark','深色']]}/></div>
      <PreferenceToggle id="shortcuts">在桌面显示应用快捷方式</PreferenceToggle>
    </Section>
    <Section name="默认工作区">
      <div className="bar"><div className="grow"><h4 className="selectable">{lib?.workspace||data.prefs.workspace||'暂未设置'}</h4>
        <p>{lib?'原始素材 '+lib.totals.raw+' 条 · 个人素材 '+lib.totals.clip+' 条':'选择两个素材库的上级目录。'}</p></div>
        <button className="btn" onClick={()=>workspace()}>更换目录</button>
      </div>
    </Section>
    <Section name="键盘快捷键">
      <div className="shortcuts">{[['打开本地视频','Ctrl O'],['应用切换','Ctrl 1 – 8'],['最小化窗口','Ctrl M'],['任务中心','Ctrl J'],['设置','Ctrl ,'],['界面缩放','Ctrl + / −'],['原始缩放','Ctrl 0'],['退出软件','Ctrl Q']].map(([a,b])=><span key={a}>{a}<kbd>{b}</kbd></span>)}</div>
    </Section>
  </>
}
function RuntimePanel(){
  const {data,act,ask,settings,refresh,toast}=desk()
  const {env}=data
  const [more,setMore]=useState('')
  const [gpu,recordGPU]=useState('')
  const testGPU=async()=>{
    setBusy(true)
    try{
      const result=await act<{h264:boolean;hevc:boolean}>('studio.gpu',{force:true})
      if(!result)return
      const accel=[result.h264?'H.264':'',result.hevc?'HEVC':''].filter(Boolean)
      recordGPU(accel.length?'NVIDIA 编码可用 · '+accel.join('、'):'未检测到可用的 NVIDIA 编码器，导出使用 CPU。')
    }finally{setBusy(false)}
  }
  const [last,setLast]=useState('')
  const [working,setBusy]=useState(false)
  const busy=!!env.busy||working
  const source=env.source==='cn'?'清华镜像':env.source==='official'?'官方源':'仅离线'
  const active=privateParts.filter(p=>p!=='bili'||env.bili)
  const failed=env.health.filter(h=>h.state==='error'&&active.includes(h.part as Part)).map(h=>h.part as Part)
  const run=async(method:DesktopMethod,args?:Input)=>{
    setBusy(true);setLast('')
    try{
      recordGPU('')
      const result=await call(method,args)
      if(result){
        const issues=(result.health||[]).filter((h:Health)=>h.state==='error')
        const line=issues.length?'已复检，仍需处理 '+issues.map((h:Health)=>h.name).join('、'):'检查完成，已启用的组件均可用'
        setLast(line);toast(line,!!issues.length)
      }
    }catch(e){const msg=(e as Error).message;setLast(msg);toast(msg,true)}
    finally{await refresh();setBusy(false)}
  }
  const install=async(parts:Part[],online=false,offline=false)=>{
    const names=env.health.filter(h=>parts.includes(h.part as Part)).map(h=>h.name).join('、')
    const sizes={media:2031748,base:3201786,bili:47363,python:0}
    const detail=online?'联网安装 '+source+' 的固定版本，约 '+bytes(parts.reduce((n,p)=>n+sizes[p],0))+'。Python 与依赖由内置包补齐。':'离线组件包 '+bytes(env.kitSize)+'，复检后自动切换。'
    const title=online?'从'+source+'安装组件':offline?'从离线包修复':'修复运行环境'
    if(!await ask({title,description:names+'\n'+detail+'\n\n安装位置\n'+env.location+'\n\n将保留上一版，未完成时保持原配置。',accept:offline?'选择修复包':'开始安装'}))return
    await run('runtime.install',{parts,online,offline})
  }
  const configure=async(action:string)=>{
    if(action==='external'&&!await ask({title:'使用本机 FFmpeg',description:'请选择可信目录，棠剪将运行其中的 ffmpeg 和 ffprobe 进行试剪。目录移除后会使用内置工具。',accept:'选择可信目录'}))return
    await run('runtime.configure',{action})
  }
  const issues=env.health.filter(h=>h.state==='error')
  return <>
    <div className="runtime-summary bar">
      <div className="row"><span className={!busy&&issues.length?'bad':''}>{busy?<Spinner/>:issues.length?<AlertCircle/>:<ShieldCheck/>}</span>
        <div><h3>{env.busy|| (busy?'正在检查':issues.length?issues.length+' 项需要处理':'运行环境正常')}</h3>
          <small>{env.health.filter(h=>h.state==='ok').length} 项可用 · {env.health.filter(h=>h.state==='off').length} 项未启用</small></div>
      </div>
      {busy?<button className="btn small" onClick={()=>act('runtime.cancel')}>停止</button>:
      <div className="row small-gap"><button className="btn" onClick={()=>run('runtime.detect')}><RefreshCw/>完整检测</button>
        {failed.length>0&&<button className="btn primary" onClick={()=>install(failed)}>一键补齐</button>}</div>}
    </div>
    {env.notice&&<p className="negative selectable">{env.notice}</p>}
    <div className="health-list">
      {env.health.map(h=><div className="health-box" key={h.part}>
        <button className="health-row" aria-expanded={more===h.part} onClick={()=>setMore(more===h.part?'':h.part)}>
          <span className={'status-dot '+h.state}/><span className="health-name">{h.name}</span>
          <small className="ellipsis">{h.version||''}</small><span className={'health-details ellipsis '+h.state}>{h.info}</span>
          <ChevronDown className={more===h.part?'opened':''}/>
        </button>
        {more===h.part&&<div className="health-extra">
          <p>{help[h.part]}</p>{h.state==='error'&&<p className="negative selectable">{h.info}</p>}{h.path&&<code className="selectable">{h.path}</code>}
          <div className="row wrap small-gap">
            {privateParts.includes(h.part as Part)&&h.state!=='off'&&<button disabled={busy} className="btn small" onClick={()=>install([h.part as Part])}>恢复内置版本</button>}
            {h.part==='media'&&<><button className="btn small" disabled={busy} onClick={()=>configure('external')}>选择本机 FFmpeg</button>
              {data.lib&&<button className="btn small" disabled={busy} onClick={testGPU}>测试硬件编码</button>}
              {env.external&&<button className="btn small" disabled={busy} onClick={()=>configure('internal')}>改用内置工具</button>}</>}
            {h.part==='media'&&gpu&&<small className="selectable">{gpu}</small>}
            {h.part==='bili'&&<button className="btn small" onClick={()=>settings('platform')}>管理 B 站接入</button>}
            {h.part==='disk'&&<button className="btn small" onClick={()=>settings('storage')}>更换工作区</button>}
          </div>
        </div>}
      </div>)}
    </div>
    <Section name="组件安装与修复" extra={<Select label="下载源" value={env.source} change={async source=>{await act('runtime.source',{source});await refresh()}} disabled={busy}>
      <option value="cn">国内优先 · 清华镜像</option><option value="official">官方源</option><option value="offline">仅离线</option></Select>}>
      <p>{env.source==='offline'?'不访问在线组件源。':'从'+source+'安装 FFmpeg、yt-dlp'+(env.bili?' 和 bilibili-cli':'')+'。'} 私有 Python 和配套依赖随包提供，不改动系统软件源或 PATH。</p>
      <div className="row wrap small-gap runtime-actions">
        {env.source!=='offline'&&<button disabled={busy} className="btn primary" onClick={()=>install(active,true)}><CloudDownload/>一键安装与配置</button>}
        <button className="btn" disabled={busy} onClick={()=>install(active)}>内置修复</button>
        <button className="btn" disabled={busy} onClick={()=>install(active,false,true)}>导入离线包</button>
        <button className="btn" disabled={busy||!env.previous} onClick={()=>configure('rollback')}><History/>回退</button>
      </div>
      <small>只安装本版已验证的组件。组件版本清单随新版 deb 一起更新。</small>
      {last&&<p className="selectable log-entry">{last}</p>}
    </Section>
  </>
}
function Models(){
  const {data,act,toast,ask}=desk()
  const {profiles,active,secure,available}=data.models
  const [id,setId]=useState(active)
  const [name,setName]=useState(''),[url,setUrl]=useState(''),[api,setApi]=useState('anthropic-messages')
  const [models,setModels]=useState(''),[selected,setSelected]=useState(''),[key,setKey]=useState('')
  const [busy,setBusy]=useState(false),[result,setResult]=useState(''),[good,setGood]=useState(false)
  const current=profiles.find(p=>p.id===id)
  const builtin=['minimax-cn','opencode-go','kimi-coding'].includes(id)
  const ids=[...new Set(models.split(/[\s,，]+/).filter(Boolean))]
  useEffect(()=>{
    setName(current?.label||'');setUrl(current?.baseUrl||'');setApi(current?.api||'openai-completions')
    setModels(current?.models.join(', ')||'');setSelected(current?.selected||'');setKey('')
  },[id,current?.selected])
  const save=async(keyFile=false)=>{
    if(!builtin&&(!current||current.baseUrl!==url||current.api!==api)){
      if(!await ask({title:'确认服务地址',description:'对话和授权的查询摘要将发送到\n'+url+'\n\n更换地址或协议时，请重新填写密钥。',accept:'信任并保存'}))return
    }
    const updated=await act<AISettings>('models',{action:'save',id,label:name,baseUrl:url,api,models,selected,key,keyFile})
    if(updated){
      setKey('');setId(updated.active)
      const p=updated.profiles.find(p=>p.id===updated.active)
      setSelected(p?.selected||'')
      toast(p?.temporary?'已保存配置，密钥仅本次运行可用':'已保存并设为当前服务')
    }
    return updated
  }
  const test=async()=>{
    setBusy(true);setResult('')
    try{
      const updated=await save()
      if(!updated)return
      const ms=await call('pi.test')
      setGood(true);setResult('连接成功 · '+(ms/1000).toFixed(2)+' 秒')
    }catch(e){setResult((e as Error).message);setGood(false)}
    finally{setBusy(false)}
  }
  const remove=async(action:string)=>{
    if(!await ask({title:action==='reset'?'清除已保存的密钥':'删除该服务商',description:'已保存的对话仍可查看。',accept:'确定',danger:true}))return
    const state=await act<AISettings>('models',{action,id})
    if(state){setId(state.active);setResult('');setKey('')}
  }
  if(data.models.problem)return <Section name="模型服务">
    <Notice>{data.models.problem}</Notice>
    <button className="btn" onClick={async()=>{
      if(!await ask({title:'保留原文件并重置模型配置',description:'在原目录保留一份完整配置，再恢复内置服务商。自定义服务需要重新填写。会话和系统密钥环不变。',accept:'保留并重置'}))return
      const result=await act<AISettings>('models',{action:'repair'})
      if(result){setId(result.active);setKey('');setResult('');toast('已保留原配置 · '+result.backup)}
    }}>保留原文件并重置</button>
  </Section>
  return <>
    <div className="bar wrap">
      <div className="row"><Select label="服务商配置" value={id} change={value=>{setId(value);setResult('')}} disabled={busy}>
        {profiles.map(p=><option key={p.id} value={p.id}>{p.label}{active===p.id?' · 当前':''}</option>)}
        {!id&&<option value="">新服务商</option>}</Select>
        <button disabled={busy} className="btn small" onClick={()=>{setId('');setResult('')}}><Plus/>新增</button>
      </div>
      <small className="row small-gap">{available?<><CheckCircle2 className="positive"/>助手已就绪</>:<><AlertCircle/>请先连接工作区</>}</small>
    </div>
    <div className="provider-form" onChange={()=>setResult('')}>
      <div className="row">
        <label className="field grow">服务商名称<input value={name} placeholder="服务商名称" disabled={builtin||busy} onChange={e=>setName(e.target.value)}/></label>
        <div className="field grow">接口协议<Select value={api} label="协议" change={setApi} disabled={builtin||busy}>
          <option value="anthropic-messages">Anthropic Messages</option><option value="openai-completions">OpenAI 兼容接口</option></Select>
        </div>
      </div>
      <label className="field">接口地址<input value={url} placeholder="https://…/v1" disabled={builtin||busy} onChange={e=>setUrl(e.target.value)}/></label>
      <label className="field">可用模型 ID · 用逗号分隔<input aria-label="可用模型 ID" disabled={busy} value={models} onChange={e=>setModels(e.target.value)}/></label>
      <div className="field">默认模型<Select value={ids.includes(selected)?selected:ids[0]||''} label="默认模型" change={setSelected} disabled={busy}>
        {ids.map(t=><option key={t}>{t}</option>)}</Select>
        {id==='minimax-cn'&&<small>DeepSeek V4.1 Flash 的请求 ID 为 DeepSeek-Flash。</small>}
      </div>
      <div className="field">服务密钥<div className="row">
        <input className="grow" aria-label="服务密钥" autoComplete="off" spellCheck={false} type="password" disabled={busy} value={key} onChange={e=>setKey(e.target.value)} placeholder={current?.hasKey?'已配置，留空保持原密钥':'输入 API 密钥'}/>
        <button className="btn" disabled={busy} onClick={()=>save(true)}><FolderOpen/>从文件导入</button>
        {current?.hasKey&&<button className="link" onClick={()=>remove('reset')}>清除</button>}
      </div></div>
      <small className="row small-gap"><Lock/>{secure&&!current?.temporary?'密钥由系统凭据服务保护。':'系统凭据服务不可用，密钥只在本次运行中保留。'}</small>
      <div className="row">
        {id&&!builtin&&<button className="btn flat negative" disabled={busy} onClick={()=>remove('delete')}>删除配置</button>}
        <div className="spacer"/>
        {busy?<button className="btn" onClick={()=>act('pi.stop')}>停止测试</button>:<button className="btn" disabled={data.chat.busy} onClick={test}>保存并测试连接</button>}
        <button disabled={busy||data.chat.busy} className="btn primary" onClick={()=>save()}>保存并启用</button>
      </div>
      {result&&<Notice good={good}>{result}</Notice>}
    </div>
    <Section name="授权与隐私">
      <PreferenceToggle id="confirmAI">每次由 Agent 提交下载前都请我确认</PreferenceToggle>
      <p>模型会收到本会话文字、工具返回的候选摘要和按需查询的库内标题。切换服务商再发送时，会附带当前会话上下文。原始视频和平台凭据留在本机。</p>
    </Section>
  </>
}

function Platforms(){
  const {data,act,refresh,qr,settings,toast}=desk()
  const [logging,login]=useState(false)
  const [checking,check]=useState(false)
  const [valid,verify]=useState<boolean>()
  const [stopping,setStopping]=useState(false)
  const {env,logged}=data
  const b=env.health.find(h=>h.part==='bili')
  const toggle=async(online=false)=>{
    setStopping(true)
    const op=env.bili?'disable':'enable'
    const res=online?await act('runtime.install',{parts:['bili'],online,enable:true}):await act('runtime.configure',{action:op})
    await refresh();setStopping(false)
    if(res)toast(op==='enable'?'B 站工具已就绪':'B 站工具已停用')
  }
  const signIn=async()=>{
    login(true)
    try{await call('bili.login');toast('已登录 B 站')}catch(e){if(!(e as Error).message.includes('已取消'))toast((e as Error).message,true)}
    finally{login(false);await refresh()}
  }
  const status=async()=>{
    check(true)
    try{verify(await act<boolean>('bili.status'))}finally{check(false)}
  }
  const busy=stopping||!!env.busy||logging||checking
  return <>
    <div className="bar platform-label">
      <div className="row"><span className="bili-art">哔</span><div><h3>哔哩哔哩</h3><small>bilibili-cli {b?.version}</small></div></div>
      <span className="row small-gap"><span className={'status-dot '+b?.state}/>{b?.state==='ok'?'已启用':b?.state==='off'?'未启用':'需要修复'}</span>
    </div>
    <Section name="Agent 工具">
      <p>支持关键词、时间范围、最新发布、热门、排行榜、UP 主投稿和作品详情。搜索结果经过确认或明确指令后，交给统一下载队列。</p>
      <div className="row wrap">
        <button className={'btn '+(!env.bili?'primary':'')} disabled={busy} onClick={()=>toggle()}>{stopping?<Spinner/>:<Plug/>}{env.bili?'停用 B 站':'初始化 B 站'}</button>
        {!env.bili&&env.source!=='offline'&&<button className="btn" disabled={busy} onClick={()=>toggle(true)}>从{env.source==='cn'?'国内镜像':'官方源'}安装</button>}
        <button className="link" onClick={()=>settings('runtime')}>查看运行环境</button>
      </div>
      {busy&&env.busy&&<small>{env.busy}</small>}
      {b?.state==='error'&&<Notice>{b.info}</Notice>}
    </Section>
    <Section name="平台账号" extra={<small>{logged?data.temporaryLogin?'本次已登录':'已保存登录态':'游客模式'}</small>}>
      <p>公开内容可以先以游客身份访问。需要登录时，可用哔哩哔哩 App 扫码。此处只使用棠剪自己的授权，不读取其他浏览器或命令行工具的登录信息。</p>
      {logged?<div className="row wrap"><UserRound/><span>{data.temporaryLogin?'仅本次运行有效':'凭据由系统保护'}</span>
        <button className="btn small spacer" disabled={!env.bili||busy} onClick={status}>{checking?<Spinner/>:null}检查登录状态</button>
        <button className="btn small" disabled={busy} onClick={async()=>{await act('bili.logout');verify(undefined);await refresh()}}>退出登录</button>
        {valid!==undefined&&<Notice good={valid}>{valid?'登录状态有效':'登录已失效，请退出后重新扫码。'}</Notice>}</div>:
        logging||qr?<div className="qr-box stack center">
          {qr?.qr?<img src={qr.qr} alt="哔哩哔哩登录码"/>:<Spinner/>}
          <small>{qr?.scanned?'请在手机上确认登录':'请打开哔哩哔哩 App 扫一扫'}</small>
          <button className="btn small" onClick={()=>act('bili.cancel')}>取消登录</button>
        </div>:<button className="btn" disabled={!env.bili||busy||b?.state!=='ok'} onClick={signIn}><QrCode/>扫码登录</button>}
    </Section>
    <Section name="其他平台"><p>抖音、小红书等平台可在「素材下载」粘贴作品分享链接。当前仅 B 站启用站内查询。</p></Section>
  </>
}
function Storage(){
  const {lib,data,act,task,workspace,ask,toast}=desk()
  const [preview,setPreview]=useState<{root:string;signature:string;files:Input[]}>()
  const [usage,setUsage]=useState<Record<string,number>>()
  const legacy=preview?.files
  const loadLegacy=async(choose=false)=>{
    const result=await act('legacy',{choose})
    if(result)setPreview(result)
  }
  const measure=async()=>setUsage(await act('storage.usage'))
  const [includeExports,setIncludeExports]=useState(true)
  const batch=async(method:DesktopMethod)=>{
    if(method==='backup'&&!await flushStudio())return toast('请先结束录音或保存当前工程，再创建备份。',true)
    const result=await act(method,method==='migration'?{signature:preview?.signature}:method==='backup'?{includeExports}:{})
    if(result){setPreview(undefined);setUsage(undefined);task(result)}
  }
  const clear=async()=>{
    if(await ask({title:'清理可重建的预览',description:'会移除当前工作区的缩略图和兼容预览，原片、片段与项目记录保留。',accept:'清理缓存'})){
      await act('cache.clear',{},'已清理可重建缓存')
      if(usage)await measure()
    }
  }
  return <>
    <Section name="素材工作区">
      <h4 className="selectable">{lib?.workspace||data.prefs.workspace||'暂未选择'}</h4>
      {data.problem&&<Notice>{data.problem}</Notice>}
      {lib&&<>
        <div className="storage-folders row">
          {(['raw','clip'] as const).map(k=><button key={k} onClick={()=>act('reveal',{kind:k})}><Folder/>
            <div><strong>{k==='raw'?'原始素材库':'个人素材库'} · {lib.totals[k]}</strong><small>{k==='raw'?'videos-materials':'person-materials'}</small></div></button>)}
        </div>
        <p>在用素材 {bytes(lib.totals.size)} · 回收站 {bytes(lib.totals.trash)} · 磁盘可用 {bytes(lib.free)}</p>
        <button className="link" onClick={measure}>统计工作区占用</button>
        {usage&&<p>工程和历史 {bytes(usage.projects)} · 成片目录 {bytes(usage.exports)} · 索引及快照 {bytes(Math.max(0,usage.index-usage.trash))} · 预览 {bytes(usage.cache)}</p>}
        <p>新工作区建议放在系统视频目录。迁移现有工作区时先在其他目录创建备份，再打开副本。</p>
      </>}
      <div className="row wrap"><button className="btn" onClick={()=>workspace()}><FolderOpen/>选择工作区</button>
        {lib&&!data.problem?<button className="btn" onClick={()=>batch('scan')}><Scan/>扫描文件</button>:data.prefs.workspace&&<button className="btn" onClick={()=>workspace('reopen')}>重新连接</button>}
      </div>
    </Section>
    {lib&&<Section name="导入旧版素材" extra={<small>{legacy?.length??lib.legacy} 项</small>}>
      <p>选择包含 bilibili-materials 或 materials 的旧目录。原文件保留，同编号会核对内容后再关联。</p>
      <div className="row wrap">
        <button className="btn" onClick={()=>loadLegacy()}><Archive/>预览旧库</button>
        <button className="btn" onClick={()=>loadLegacy(true)}><FolderOpen/>选择旧库目录</button>
      </div>
      {legacy&&<><small className="selectable">{preview?.root}</small>
        {!legacy.length&&<p>此目录中未发现可迁移的旧库记录。</p>}
        <div className="legacy scroll">{legacy.map((row,i)=><div key={i}><div className="bar"><strong className="ellipsis">{row.title}</strong><small>{row.state}</small></div>
        <small className="selectable">{row.source} → {row.target}</small></div>)}</div>
        <p>待复制 {bytes(legacy.reduce((total,r)=>total+(r.state==='待导入'?r.size:0),0))}，待核对版本 {legacy.filter(r=>r.state==='待核对版本').length} 项。</p>
        <div className="row"><button className="btn primary" disabled={!legacy.length} onClick={()=>batch('migration')}>确认导入</button><button className="btn" onClick={()=>setPreview(undefined)}>取消</button></div></>}
    </Section>}
    <Section name="备份与恢复">
      <p>备份请保存到工作区以外。包含双库、回收站、分析索引、素材项目、剪辑工程和历史版本，保存前会试读工程。</p>
      <label className="row small-gap"><input type="checkbox" checked={includeExports} onChange={e=>setIncludeExports(e.target.checked)}/>同时复制 exports 中的成片、审片和来源表</label>
      <p>服务密钥、登录信息、Agent 会话、执行记录和缓存不会随备份导出。恢复后请在 exports 目录查看成片。</p>
      <div className="row wrap">
        <button className="btn primary" disabled={!lib} onClick={()=>batch('backup')}><Database/>创建备份</button>
        <button className="btn" onClick={()=>workspace('restore')}><RotateCcw/>打开备份</button>
        <button className="btn" onClick={()=>workspace('upgrade')}>导入旧版副本</button>
      </div>
    </Section>
    {lib&&<Section name="本机预览缓存" extra={<small>{bytes(lib.cache)}</small>}><button className="btn" onClick={clear}><Trash2/>清理缓存</button></Section>}
    {!!lib?.issues.length&&<Section name="最近的文件问题">{lib.issues.map((s,i)=><p key={i} className="selectable">{s}</p>)}</Section>}
  </>
}
export function Settings({tab,onTab}:{tab:SettingsTab;onTab:(name:SettingsTab)=>void}){
  const {data}=desk()
  const view={general:<General/>,runtime:<RuntimePanel/>,local:<LocalModels/>,model:<Models/>,platform:<Platforms/>,storage:<Storage/>}
  return <div className="settings-layout">
    <aside className="settings-side col">
      <div className="settings-title"><img src="icon.png"/><div><strong>棠剪</strong><small>v{data.version}</small></div></div>
      {panels.map(([id,label,Icon])=><button key={id} onClick={()=>onTab(id)} className={tab===id?'selected':''}>
        <Icon/>{label}{id==='runtime'&&data.env.health.some(h=>h.state==='error')&&<span className="status-dot error spacer"/>}
      </button>)}
    </aside>
    <div key={tab} className="settings-page scroll grow">
      <h1>{titleOf(tab)}</h1>{view[tab]}
    </div>
  </div>
}
