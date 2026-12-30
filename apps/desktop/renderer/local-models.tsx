import {useEffect,useRef,useState} from 'react'
import {AudioLines,Check,Cpu,Download,FolderOpen,Gauge,HardDrive,Image,MemoryStick,Monitor,RefreshCw,Trash2} from 'lucide-react'
import {bytes,call,desk,Notice,Section,Select,Spinner,type DesktopMethod,type Input} from './common'
import './local-models.css'

type Capacity={total:number;free:number}
type GPU=Capacity&{index:number;name:string;uuid:string;display:boolean;driver:string;compute:number}
type Hardware={cpu:string;cores:number;threads:number;device:string;selected?:GPU;gpus:GPU[];driver:boolean;memory:Capacity;disk:Capacity;cpuInstalled:boolean;cudaInstalled:boolean}
type Stats={device:string;fallback?:string;peakRam:number;peakVram?:number;launches:number;time:number}
type Timing={samples:number[];load:number;units:number}
type Item={id:string;kind:'vision'|'voice'|'runtime';name:string;precision:string;version:string;usage:string;ram:number;vram:number;
  installed:boolean;active:boolean;verified:boolean;fit:keyof typeof fits;reason:string;size:number;download:number;conversionDownload:number|null;sources:string[]
  last?:Stats;benchmark?:Stats&{result:Timing};estimate?:Timing&{hardware:string}}
type Task={id:string;state:string;done:number;total:number;speed:number;phase:string;error?:string;source:string;host?:string}
type Catalog={hardware:Hardware;items:Item[];tasks:Task[];settings:{device:string;source:string;mirror:string;folder?:string};
  storage:{location:string;weights:number;runtimes:number;cache:number}}
const tabs=['硬件概览','模型商店','已安装','下载管理','存储与下载源']
const fits={recommended:'推荐使用',runnable:'可以运行',tight:'配置吃紧',unsupported:'暂不支持'}
const sources:Record<string,string>={auto:'自动选源',hf:'Hugging Face',mirror:'HF-Mirror',github:'GitHub Releases',custom:'自定义镜像',offline:'仅离线'}
const states:Record<string,string>={paused:'已暂停',running:'下载中',failed:'失败',done:'已安装'}
const seconds=(s:number)=>s<120?+(s.toFixed(2))+' 秒':+(s/60).toFixed(1)+' 分钟'
function deviceName(hw:Hardware,id:string){
  if(id==='cpu')return 'CPU'
  const gpu=hw.gpus.find(g=>g.uuid===id)
  return gpu?'GPU '+gpu.index:'未连接的 GPU'
}
function Meter({value,label}:{value:Capacity;label:string}){
  const percent=value.total?Math.round(100*(1-value.free/value.total)):0
  return <div className="lm-meter"><div className="bar"><span>{label} · 已用 {percent}%</span><span>{bytes(value.free)} 可用 / {bytes(value.total)}</span></div>
    <progress aria-label={label+'占用'} value={percent} max={100}/></div>
}
function Performance({item:m,hw}:{item:Item;hw:Hardware}){
  const b=m.benchmark,t=b?.result||m.estimate
  if(!t)return <p>推理速度暂无数据 · 安装后可在本机测速</p>
  const min=Math.min(...t.samples)/t.units,max=Math.max(...t.samples)/t.units
  return <div className="lm-perf">
    <strong>{b?'本机实测 · '+deviceName(hw,b.device):'参考估算 · '+m.estimate?.hardware}</strong>
    {m.kind==='vision'?<p>每秒 {(1/max).toFixed(1)}–{(1/min).toFixed(1)} 帧<br/>1,000 帧约 {seconds(min*1000)} 至 {seconds(max*1000)}</p>
      :<p>转写 10 分钟约 {seconds(min*600)} 至 {seconds(max*600)}</p>}
    <p>首次加载 {seconds(t.load)}{b&&<> · 峰值内存 {bytes(b.peakRam)}<br/>峰值显存 {b.peakVram?bytes(b.peakVram):b.device==='cpu'?'未使用':'暂无数据'}</>}</p>
  </div>
}

export function LocalModels(){
  const {act,ask,refresh,data,workspace}=desk()
  const [catalog,set]=useState<Catalog>(),[page,tab]=useState(0),[error,fail]=useState(''),[busy,work]=useState('')
  const [kind,cap]=useState(''),[fit,rate]=useState(''),[size,limit]=useState(''),[state,show]=useState('')
  const [once,pick]=useState<Record<string,string>>({}),[mirror,edit]=useState<string>()
  const seq=useRef(0)
  const load=async()=>{
    const n=++seq.current
    try{
      const result=await call<Catalog>('runtime.models')
      if(n===seq.current){set(result);fail('')}
    }catch(e){if(n===seq.current)fail((e as Error).message)}
  }
  useEffect(()=>{
    if(!data.lib)return
    void load()
    const timer=setInterval(()=>{if(!document.hidden)void load()},catalog?.tasks.some(t=>t.state==='running')?850:6500)
    return ()=>{clearInterval(timer);seq.current++}
  },[!!data.lib,!!catalog?.tasks.some(t=>t.state==='running')])
  const run=async(method:DesktopMethod,args:Input,message='')=>{
    work(method);fail('')
    try{
      const result=await act(method,args,message)
      if(result){await load();await refresh()}
      return !!result
    }finally{work('')}
  }
  const storage=(action:string,opts:Input={})=>run('runtime.model.storage',{action,...opts})
  if(!data.lib)return <Notice>先连接工作区才能管理本机共享模型。 <button className="link" onClick={()=>workspace()}>连接工作区</button></Notice>
  if(error)return <Notice>{error} <button className="link" onClick={load}>重试</button> <button className="link" onClick={()=>storage('default')}>使用默认目录</button></Notice>
  if(!catalog)return <Spinner/>
  const {hardware:h,items,tasks,settings,storage:space}=catalog
  const running=tasks.some(t=>t.state==='running'),locked=!!busy||running,offline=settings.source==='offline'
  const selected=h.selected
  const models=items.filter(i=>i.kind!=='runtime')
  const filtered=items.filter(m=>page===2?m.installed:
    m.kind!=='runtime'&&(!kind||m.kind===kind)&&(!fit||fit===m.fit)&&(!size||(
      size==='s'?m.size<=256*2**20:size==='m'?m.size>256*2**20&&m.size<=512*2**20:m.size>512*2**20
    ))&&(!state|| (state==='active'?m.active:state==='yes'?m.installed:!m.installed)))
  const source=(m:Item,t?:Task)=>once[m.id]||t?.source||(m.sources.includes(settings.source)?settings.source:'auto')
  const convert=(m:Item)=>!!m.conversionDownload&&(['hf','mirror'].includes(source(m))||source(m)==='auto'&&!settings.mirror)
  const downloadSize=(m:Item)=>convert(m)?m.conversionDownload!:m.download
  const chooseSource=(m:Item,t?:Task)=><Select label={m.name+' '+m.precision+' 来源'} value={source(m,t)} disabled={locked||offline}
      change={v=>pick({...once,[m.id]:v})}>{m.sources.map(v=><option key={v} value={v}>{sources[v]}</option>)}</Select>
  const download=async(m:Item)=>{
    const cpu=m.kind!=='runtime'&&!h.cpuInstalled?items.find(i=>i.id==='cpu'):undefined
    const from=source(m)
    if(!await ask({title:'下载并安装 '+m.name+' '+m.precision,description:sources[from]+' · '+bytes(downloadSize(m)+(cpu?.download||0))+
      (cpu?'，包含共享 CPU 环境。':'。')+(convert(m)?'下载 FP32 权重和 PyPI 转换工具，在本机转换并复用已校验的缓存。':'')+(m.id==='cuda'?'包含 GitHub 推理库和 PyPI 的 NVIDIA 依赖。':'')+
      '\n校验通过后安装到 '+space.location,accept:'开始下载'}))return
    if(await run('runtime.model.download',{id:m.id,source:from}))tab(3)
  }
  const remove=async(m:Item)=>{
    if(await ask({title:'卸载 '+m.name+' '+m.precision,description:'将释放 '+bytes(m.size)+'。'+(m.active?'对应功能将停止使用此模型。':'')+'已生成的工程和素材会保留。',accept:'卸载',danger:true}))
      await run('runtime.model.remove',{id:m.id},'已卸载')
  }
  const card=(m:Item)=>{
    const runtime=m.kind==='runtime',task=tasks.find(t=>t.id===m.id&&t.state!=='done')
    const Icon=runtime?Cpu:m.kind==='vision'?Image:AudioLines
    return <article key={m.id} className={'lm-card stack '+(m.active?'active':'')} data-model={m.id}>
      <header className="row"><span className="lm-icon"><Icon/></span><div className="grow"><strong>{m.name}</strong> <small>{m.precision}</small>
        <p>{m.version}</p></div>{m.installed&&<small className="positive row small-gap"><Check/>{m.active?'已启用':'已安装'}</small>}</header>
      <div><h4>{m.usage}</h4><p><b className={'lm-fit '+m.fit}>{fits[m.fit]}</b> · {m.reason}</p></div>
      <div className="lm-spec"><span>下载 <b>{bytes(downloadSize(m))}</b></span><span>安装 <b>{bytes(m.size)}</b></span>
        {!runtime&&<><span>建议内存 <b>{bytes(m.ram*2**20)}</b></span><span>建议显存 <b>{bytes(m.vram*2**20)}</b></span></>}</div>
      {!runtime&&<Performance item={m} hw={h}/>}
      {m.installed&&m.last&&<p className="selectable">上次运行 · {deviceName(h,m.last.device)} {m.last.launches>0?' · 已验证 CUDA':''}
        {m.last.fallback&&<span className="negative"> · 已回退 CPU，{m.last.fallback}</span>}</p>}
      <footer className="stack">
      {m.installed?<div className="row wrap small-gap">
        {!runtime&&<><button className="btn small primary" disabled={locked||m.active} onClick={()=>run('runtime.model.activate',{id:m.id},'已切换模型')}>{m.active?'已启用':'启用'}</button>
          <button className="btn small" disabled={locked} onClick={()=>run('runtime.model.benchmark',{id:m.id},'本机测速完成')}><Gauge/>测速</button></>}
        <button className="btn small flat spacer" disabled={locked} onClick={()=>remove(m)}><Trash2/>卸载</button></div>:
        task?<button className="btn small" onClick={()=>tab(3)}>{states[task.state]} · 查看任务</button>:<>
        {!offline&&convert(m)&&<p>下载 FP32 权重后在本机转换，已缓存的文件可复用。</p>}
        {!offline&&<div className="row wrap small-gap">{chooseSource(m)}
          <button className="btn small primary" disabled={locked||!m.verified||m.fit==='unsupported'} onClick={()=>download(m)}><Download/>下载并安装</button></div>}
        <div className="row wrap small-gap">
          <button disabled={locked||!m.verified} className="btn small" onClick={()=>run('runtime.model.import',{id:m.id},'已校验并安装')}><FolderOpen/>导入文件</button>
          <button disabled={locked||!m.verified} className="btn small flat" onClick={()=>run('runtime.model.import',{id:m.id,directory:true},'已校验并安装')}>从目录导入</button>
        </div></>}
      </footer>
    </article>
  }
  return <div className="lm stack">
    <nav className="row wrap" aria-label="本地模型">{tabs.map((v,i)=><button key={v} aria-pressed={page===i} onClick={()=>tab(i)}>{v}
      {i===3&&running&&<Spinner/>}</button>)}<button title="刷新硬件与模型" className="spacer" onClick={load}><RefreshCw/></button></nav>
    {!!busy&&<div role="status" className="row"><Spinner/>{busy.endsWith('benchmark')?'正在本机测速…':busy.endsWith('import')?'正在校验并试运行…':'正在处理…'}</div>}
    {page===0&&<>
      <Section name="推理设备" extra={<Select label="推理设备" value={settings.device} disabled={locked} change={device=>storage('settings',{device})}>
        <option value="auto">自动选择</option><option value="cpu">仅使用 CPU</option>
        {h.gpus.map(g=><option key={g.uuid} value={g.uuid}>GPU {g.index} · {g.name}</option>)}
        {!['auto','cpu'].includes(h.device)&&!h.gpus.some(g=>g.uuid===h.device)&&<option value={h.device}>设备未连接</option>}
      </Select>}>
        <p>{selected?'首选 GPU '+selected.index+' · '+selected.name+(h.cudaInstalled?'，显存不足时回退 CPU。':'，安装 CUDA 环境后可用。'):
          h.device==='cpu'?'已指定 CPU。':'未检测到可用的 NVIDIA 显卡，将使用 CPU。'} 自动模式优先选择不承担显示任务的显卡。</p>
        <div className="lm-grid">
          <div className="lm-tile"><h4><Cpu/>{h.cpu}</h4><p>{h.cores} 核心 / {h.threads} 线程</p><Meter value={h.memory} label="内存"/></div>
          <div className="lm-tile"><h4><HardDrive/>模型磁盘</h4><p className="ellipsis" title={space.location}>{space.location}</p><Meter value={h.disk} label="磁盘"/></div>
          {h.gpus.map(g=><div key={g.uuid} className="lm-tile" title={g.uuid}><h4><Monitor/>GPU {g.index} · {g.name}</h4>
            <p>{g.display?'显示中':'非显示显卡'} · 驱动 {g.driver} · 计算能力 {g.compute}</p><Meter value={g} label="显存"/></div>)}
        </div>
      </Section>
      <div className="bar"><h3 className="row"><MemoryStick/>共享推理环境</h3><button className="link" onClick={()=>tab(1)}>浏览模型商店 →</button></div>
      <p>CPU 环境提供基础推理和回退。CUDA 环境可选，两个环境均供图文检索与语音识别复用。</p>
      <div className="lm-grid">{items.filter(m=>m.kind==='runtime').map(card)}</div></>}
    {(page===1||page===2)&&<>
      {page===1&&<div className="row wrap small-gap lm-filters">
        <Select label="模型能力" value={kind} change={cap}><option value="">全部能力</option><option value="vision">图文检索</option><option value="voice">语音识别</option></Select>
        <Select label="硬件适配" value={fit} change={rate}><option value="">全部适配</option>{Object.entries(fits).map(([v,label])=><option key={v} value={v}>{label}</option>)}</Select>
        <Select label="模型大小" value={size} change={limit}><option value="">安装大小</option><option value="s">≤ 256 MB</option><option value="m">256–512 MB</option><option value="l">&gt; 512 MB</option></Select>
        <Select label="安装状态" value={state} change={show}><option value="">全部状态</option><option value="yes">已安装</option><option value="no">未安装</option><option value="active">已启用</option></Select>
      </div>}
      {!h.cpuInstalled&&<Notice>下载模型时会一并安装 CPU 环境。本地导入前，请先在<button className="link" onClick={()=>tab(0)}>硬件概览</button>安装 CPU 环境。</Notice>}
      <div className="bar wrap"><small>{filtered.length} 个结果 · {models.filter(m=>m.active).length} 个模型已启用</small>
        <button className="link" onClick={()=>tab(4)}>{sources[settings.source]} · 设置下载源</button></div>
      <div className="lm-grid">{filtered.map(card)}</div>
      {!filtered.length&&<p>{page===2?'还没有安装组件。':'没有符合条件的模型。'} <button className="link" onClick={()=>{cap('');rate('');limit('');show('');tab(1)}}>查看全部模型</button></p>}
      <small>测速使用三轮固定画面或合成音频，耗时按推理速度折算，不含媒体解码。显存为进程采样峰值。首次加载单独计时。</small>
    </>}
    {page===3&&<>
      {!tasks.length&&<Section name="暂无下载任务"><p>下载中断后可在这里继续，已校验的文件将复用。</p><button className="btn" onClick={()=>tab(1)}>浏览模型商店</button></Section>}
      {tasks.map(t=>{
        const m=items.find(i=>i.id===t.id)!
        const control=(action:string)=>run('runtime.model.control',{action,id:t.id,source:source(m,t)})
        return <Section key={t.id} name={m.name+' · '+m.precision} extra={<small>{t.state==='running'?t.phase:states[t.state]}</small>}>
          <progress aria-label={m.name+' 下载进度'} value={t.done} max={t.total}/>
          <div className="bar wrap"><small>{bytes(t.done)} / {bytes(t.total)} · {Math.floor(100*t.done/t.total)}%</small>
            <small>{t.host||sources[t.source]}{t.speed>0&&' · '+bytes(t.speed)+'/秒 · 剩余 '+seconds((t.total-t.done)/t.speed)}</small></div>
          {t.error&&<div className="negative selectable">{t.error}</div>}
          <div className="row wrap small-gap">
          {t.state==='done'?<button className="link" onClick={()=>tab(2)}>查看已安装</button>:<>
            {t.state==='running'?<button className="btn small" onClick={()=>control('pause')}>暂停</button>:<>
              {chooseSource(m,t)}<button className="btn small primary" disabled={locked||offline} onClick={()=>control('resume')}>{t.state==='failed'?'重试':'继续'}</button></>}
            <button className="btn small" onClick={async()=>{if(await ask({title:'取消并清除本次下载？',danger:true,accept:'取消下载'}))await control('cancel')}}>取消下载</button></>}
          </div>
        </Section>
      })}
    </>}
    {page===4&&<>
      <Section name="模型存储"><p className="selectable">{space.location}</p><Meter value={h.disk} label="磁盘"/>
        <div className="row wrap"><small>权重 {bytes(space.weights)}</small><small>推理环境 {bytes(space.runtimes)}</small><small>下载缓存 {bytes(space.cache)}</small></div>
        <div className="row wrap small-gap"><button className="btn" disabled={locked} onClick={()=>storage('directory')}>更换目录</button>
          {settings.folder&&<button className="btn" disabled={locked} onClick={()=>storage('default')}>默认目录</button>}
          <button className="btn" disabled={locked||!space.cache} onClick={async()=>{if(await ask({title:'清除下载缓存？',description:'会移除已暂停的进度与下载记录，已安装模型保留。',accept:'清除缓存'}))await storage('clear')}}>清理缓存</button></div>
        <p>所选目录下会建立 TangVideoModels 文件夹。各目录独立保留模型与启用状态，切换目录不会移动或删除文件。</p>
      </Section>
      <Section name="默认下载源" extra={<Select label="模型默认下载源" value={settings.source} disabled={locked} change={source=>storage('settings',{source,mirror:mirror??settings.mirror})}>
        {Object.entries(sources).map(([id,name])=><option key={id} value={id}>{name}</option>)}</Select>}>
        <p>仅离线模式禁止模型和依赖联网。自动选源会尝试自定义镜像、原始仓库和可用的 HF-Mirror。CUDA 依赖来自 PyPI。</p>
        <div className="row"><input className="grow" aria-label="自定义镜像地址" placeholder="https://example.org/models" value={mirror??settings.mirror} onChange={e=>edit(e.target.value)}/>
          <button className="btn" disabled={locked} onClick={()=>storage('settings',{mirror:mirror??settings.mirror})}>保存镜像</button></div>
        <p>镜像按「组件 ID / 源文件名」组织。仅接受清单内的文件，并在安装前校验 SHA-256。离线包使用 .tangmodel 格式。</p>
      </Section>
    </>}
  </div>
}
