import {useEffect,useState} from 'react'
import {ArrowLeft,CheckCircle2,ChevronDown,ExternalLink,Eye,EyeOff,FolderOpen,Lock,Plug,Plus,RefreshCw,Search,Star,X} from 'lucide-react'
import {call,desk,IconButton,Notice,Section,Select,Spinner,type AISettings,type ModelCatalog,type Provider,type ProviderPreset} from './common'
import {ModelOptions,mergeParameters} from './model-parameters'
import './model-services.css'

const icons:Record<string,string>={'minimax-cn':'minimax','opencode-go':'opencode-logo-light','kimi-coding':'kimi',moonshot:'kimi'}
function Brand({preset}:{preset?:ProviderPreset}){
  return <span className="provider-icon">{preset?.baseUrl
    ?<img src={'providers/'+(icons[preset.id]||preset.id)+'.svg'} alt=""/>
    :<Plug/>}</span>
}
function SearchBox({label,value,change}:{label:string;value:string;change:(v:string)=>void}){
  return <div className="provider-search row"><Search/>
    <input aria-label={label} placeholder={label} value={value} onChange={e=>change(e.target.value)}/>
    {value&&<IconButton title="清空搜索" onClick={()=>change('')}><X/></IconButton>}
  </div>
}
function Picker({presets,choose,cancel}:{presets:ProviderPreset[];choose:(p:ProviderPreset)=>void;cancel:()=>void}){
  const [query,search]=useState('')
  const matches=presets.filter(p=>[p.label,p.aliases,p.id,p.group,p.baseUrl].join(' ').toLowerCase().includes(query.trim().toLowerCase()))
  return <div className="provider-form">
    <div className="bar"><h3>选择服务商</h3><button className="link" onClick={cancel}>取消</button></div>
    <SearchBox label="搜索服务商" value={query} change={search}/>
    {[...new Set(matches.map(p=>p.group))].map(group=><div key={group} className="stack small-gap">
      <small>{group}</small>
      <div className="provider-grid">{matches.filter(p=>p.group===group).map(p=>
        <button className="provider-option" key={p.id} onClick={()=>choose(p)}><Brand preset={p}/><span>{p.label}</span></button>)}</div>
    </div>)}
    {!matches.length&&<p>没有匹配的服务商。清空搜索后可选择自定义接口。</p>}
  </div>
}

// Reuse a factory slot only while it still contains the untouched defaults.
function unusedSlot(profiles:Provider[],preset?:ProviderPreset){
  return preset?.builtin?profiles.find(p=>p.id===preset.id&&!p.hasKey&&p.models.length===1&&p.selected===preset.models?.[0]):undefined
}
function initialName(profiles:Provider[],preset?:ProviderPreset){
  if(!preset?.baseUrl)return ''
  if(unusedSlot(profiles,preset))return preset.label
  let label=preset.label
  for(let n=2;profiles.some(p=>p.label===label);n++)label=preset.label+' ('+n+')'
  return label
}

type Page={edit:string}|{add:ProviderPreset}|'choose'
export function ModelServices(){
  const {data,act,ask,toast}=desk()
  const {profiles,active,presets=[],problem}=data.models
  const [page,show]=useState<Page>({edit:active})
  const back=()=>show({edit:active})
  if(problem)return <Section name="模型服务">
    <Notice>{problem}</Notice>
    <button className="btn" onClick={async()=>{
      if(!await ask({title:'保留原文件并重置模型配置',description:'在原目录保留一份完整配置，再恢复内置服务商。自定义服务需要重新填写。会话和系统密钥环不变。',accept:'保留并重置'}))return
      const result=await act<AISettings>('models',{action:'repair'})
      if(result){show({edit:result.active});toast('已保留原配置 · '+result.backup)}
    }}>保留原文件并重置</button>
  </Section>
  if(page==='choose')return <Picker presets={presets} choose={add=>show({add})} cancel={back}/>
  const adding='add' in page
  const current=adding?undefined:profiles.find(p=>p.id===page.edit)??profiles.find(p=>p.id===active)
  const preset=adding?page.add:presets.find(p=>p.baseUrl===current?.baseUrl&&p.api===current.api)
  return <ProviderForm key={current?[current.id,current.baseUrl,current.api,current.selected,current.hasKey].join('|'):'new-'+preset?.id}
    current={current} preset={preset} show={show}/>
}

type Operation='discover'|'test'|'save'|'import'|'reset'|'delete'
function ProviderForm({current,preset,show}:{current?:Provider;preset?:ProviderPreset;show:(p:Page)=>void}){
  const {data,ask,toast,act,refresh}=desk()
  const {profiles,active,secure,available,presets=[]}=data.models
  const [name,setName]=useState(()=>current?.label||initialName(profiles,preset))
  const [url,setUrl]=useState(current?.baseUrl||preset?.baseUrl||'')
  const [api,setApi]=useState<Provider['api']>(current?.api||preset?.api||'openai-completions')
  const [advanced,expand]=useState(!url)
  const [key,setKey]=useState(''),[keyToken,setToken]=useState(''),[visible,reveal]=useState(false)
  const [selected,select]=useState(current?.selected||'')
  const [models,check]=useState(current?.models||[])
  const [parameters,setParameters]=useState<ModelCatalog>(current?.parameters||{})
  const [online,setOnline]=useState<string[]>()
  const [manual,setManual]=useState<string[]>([])
  const [query,search]=useState(''),[manualInput,enter]=useState<string>()
  const [trusted,trust]=useState(false)
  useEffect(()=>{
    if(!keyToken)return
    return ()=>{void call('models.importKey',{release:keyToken}).catch(()=>{})}
  },[keyToken])
  const [onlyChecked,limit]=useState(false)
  const [pending,run]=useState<Operation>()
  const [notice,report]=useState<{good?:boolean;text:string}>()
  const baseUrl=url.trim().replace(/\/+$/,'')
  const same=current?.baseUrl===baseUrl&&current.api===api
  const known=presets.find(p=>p.baseUrl&&p.baseUrl===baseUrl&&p.api===api)
  const builtin=!!current&&current.id===preset?.id&&preset.builtin
  const saved=same&&current?.hasKey
  const reuse=!current&&known?.id===preset?.id&&name===preset?.label?unusedSlot(profiles,preset):undefined
  const ready=!!(baseUrl&&(key.trim()||keyToken||saved))
  const busy=!!pending
  const locked=busy||data.chat.busy
  const resetKey=(value='',token='')=>{
    setKey(value);setToken(token);setOnline(undefined);limit(false);report(undefined)
  }
  const changeEndpoint=()=>{
    resetKey();reveal(false);trust(false);search('');setParameters({})
  }
  const fetchModels=async(ids:string[])=>{
    const result=await call<{models:string[];parameters:ModelCatalog}>('models.discover',{
      id:current?.id||'',api,baseUrl,key,keyToken,models:ids
    })
    setParameters(old=>mergeParameters(old,result.parameters))
    setOnline(result.models);search('');limit(false)
    return result.parameters
  }
  const lookupCatalog=async(ids:string[])=>{
    const result=await call<{parameters:ModelCatalog}>('models.discover',{api,baseUrl,models:ids,catalogOnly:true}).catch(()=>null)
    if(result)setParameters(old=>mergeParameters(old,result.parameters))
    return result?.parameters||{}
  }
  const submit=async(op:Operation)=>{
    if(busy)return
    report(undefined);run(op)
    try{
      if(op==='delete'||op==='reset'){
        if(!await ask({title:op==='reset'?'清除已保存的密钥':'删除该服务商',description:'已保存的对话仍可查看。',accept:'确定',danger:true}))return
        const state=await call<AISettings>('models',{action:op,id:current?.id})
        resetKey();await refresh();show({edit:state.active})
        return
      }
      if(op==='import'){
        const token=await call<string|null>('models.importKey',{baseUrl,api})
        if(token){resetKey('',token);reveal(false)}
        return
      }
      if(!same&&(!known||known.id!==preset?.id)&&!trusted){
        if(!await ask({title:'确认服务地址',description:'密钥和模型请求将发送到\n'+baseUrl+'\n\n请确认你信任此地址。',accept:'信任并继续'}))return
        trust(true)
      }
      if(op==='discover'){
        await fetchModels(models)
        return
      }
      let resolved=parameters
      // Testing an older saved preset also fills metadata on the first use.
      // Simply opening settings or saving a key never sends a model request.
      if(op==='test'&&known&&!online&&!parameters[selected]?.context){
        const found=await fetchModels(models).catch(()=>lookupCatalog(models))
        resolved=mergeParameters(parameters,found)
      }
      const picked=Object.fromEntries(models.filter(m=>Object.hasOwn(resolved,m)).map(m=>[m,resolved[m]]))
      const draft={id:current?.id||'',api,baseUrl,key,keyToken,selected,parameters:picked}
      if(op==='test'){
        const ms=await call<number>('pi.test',{...draft,draft:true})
        report({good:true,text:'连接成功 · '+selected+' · '+(ms/1000).toFixed(2)+' 秒'})
      }else{
        const updated=await call<AISettings>('models',{...draft,id:reuse?.id||draft.id,action:'save',label:name,models})
        const profile=updated.profiles.find(p=>p.id===updated.active)
        resetKey();reveal(false);await refresh();show({edit:updated.active})
        toast(profile?.temporary?'已保存配置，密钥仅本次运行可用':'已保存并设为当前服务')
      }
    }catch(e){
      if(op==='discover'&&known){
        const ids=[...new Set([...models,...(known.models||[])])]
        if(ids.length)await lookupCatalog(ids)
      }
      report({text:(e as Error).message+(op==='discover'?'。可重试或手动添加模型。':'')})
    }finally{run(undefined)}
  }
  const update=(next:string[],preferred=selected)=>{
    if(next.length>50){report({text:'最多选择 50 个模型'});return false}
    if(!next.length)limit(false)
    report(undefined);check(next);select(next.includes(preferred)?preferred:next[0]||'')
    return true
  }
  const addManual=async()=>{
    const ids=manualInput?.split(/[\s,，]+/).filter(Boolean)||[]
    if(!ids.length||ids.some(id=>!/^[-a-zA-Z0-9._/:+]{1,160}$/.test(id))){
      report({text:'请输入有效的模型 ID，多个 ID 可用逗号分隔'});return
    }
    if(update([...new Set([...models,...ids])])){
      setManual([...new Set([...manual,...ids])]);enter(undefined);search('')
      const missing=ids.filter(m=>!parameters[m])
      if(known&&missing.length){
        run('discover')
        try{
          if(ready&&!online&&known.id===preset?.id)await fetchModels([...models,...ids]).catch(()=>lookupCatalog(missing))
          else await lookupCatalog(missing)
        }finally{run(undefined)}
      }
    }
  }
  const listed=new Set(online)
  const suggestions=known?.models||[]
  const options=[...new Set([...(online||suggestions),...manual,...(current?.models||[]),...models])]
  const filtered=(onlyChecked?models:options).filter(id=>id.toLowerCase().includes(query.trim().toLowerCase()))
  const more=<div className="stack">
    <div className="row wrap">
      <label className="field grow">服务商名称<input value={name} placeholder="服务商名称" maxLength={48} disabled={busy||builtin} onChange={e=>setName(e.target.value)}/></label>
      <div className="field grow">接口协议<Select value={api} label="协议" change={v=>{setApi(v as Provider['api']);changeEndpoint()}} disabled={busy||builtin}>
        <option value="anthropic-messages">Anthropic Messages</option><option value="openai-completions">OpenAI 兼容接口</option></Select>
      </div>
    </div>
    <label className="field">接口地址<input value={url} placeholder="https://…/v1" disabled={busy||builtin} onChange={e=>{setUrl(e.target.value);changeEndpoint()}}/></label>
  </div>
  return <>
    {current?<div className="bar wrap">
      <Select label="服务商配置" value={current.id} change={edit=>show({edit})} disabled={busy} css="grow">
        {profiles.map(p=><option key={p.id} value={p.id}>{p.label} · {p.selected}{active===p.id?' · 当前':''}</option>)}
      </Select>
      <button disabled={busy} className="btn" onClick={()=>show('choose')}><Plus/>新增服务商</button>
    </div>:<div className="bar">
      <button className="link" disabled={busy} onClick={()=>show('choose')}><ArrowLeft/>更换服务商</button>
      <button className="link" disabled={busy} onClick={()=>show({edit:active})}>取消</button>
    </div>}
    <div className="provider-form">
      <div className="bar wrap">
        <div className="row grow"><Brand preset={known}/><div className="grow">
          <h3 className="ellipsis">{name.trim()||preset?.label||'自定义接口'}</h3>
          {baseUrl&&<small className="selectable">{baseUrl}</small>}
        </div></div>
        {current?.id===active&&<small className="row positive small-gap"><CheckCircle2/>当前服务</small>}
      </div>
      {!available&&<Notice>请先连接工作区。</Notice>}
      {advanced&&more}
      {advanced&&!builtin&&<small>更改地址或协议后需重新填写密钥。</small>}
      <div className="bar"><label htmlFor="provider-key">API Key</label>
        {known?.keys&&<button className="link" onClick={()=>act('models.keys',{id:known.id})}>获取密钥<ExternalLink/></button>}
      </div>
      <div className="row small-gap wrap">
        <div className="provider-key grow">
          <input id="provider-key" aria-label="服务密钥" autoComplete="off" spellCheck={false} type={visible?'text':'password'} disabled={busy} value={key} onChange={e=>resetKey(e.target.value)}
            placeholder={keyToken?'已导入文件密钥':saved?'已配置，留空沿用原密钥':'粘贴 API Key'}/>
          {keyToken?<IconButton title="取消导入" disabled={busy} onClick={()=>resetKey()}><X/></IconButton>
            :<IconButton title={visible?'隐藏密钥':'显示密钥'} onClick={()=>reveal(!visible)}>{visible?<EyeOff/>:<Eye/>}</IconButton>}
        </div>
        <button className="btn" disabled={busy||!baseUrl} onClick={()=>submit('import')}><FolderOpen/>从文件导入</button>
        {saved&&<button className="link negative" disabled={locked} onClick={()=>submit('reset')}>清除</button>}
      </div>
      <small className="row small-gap"><Lock/>{secure&&!current?.temporary?'密钥由系统凭据服务保护。':'系统凭据服务不可用，密钥只在本次运行中保留。'}</small>
      <div className="bar wrap">
        <button className={'btn '+(online?'':'tinted')} disabled={busy||!ready} onClick={()=>submit('discover')}>
          {pending==='discover'?<Spinner/>:<RefreshCw/>}{pending==='discover'?'获取中…':online?'刷新列表':'获取模型列表'}
        </button>
        <button className="link" disabled={busy} onClick={()=>enter(manualInput===undefined?'':undefined)}><Plus/>手动添加模型</button>
      </div>
      {manualInput!==undefined&&<div className="row">
        <input className="grow" disabled={busy} aria-label="可用模型 ID" placeholder="模型 ID，多个可用逗号分隔" value={manualInput} onChange={e=>enter(e.target.value)} onKeyDown={e=>{if(e.key==='Enter'&&!e.nativeEvent.isComposing)addManual()}}/>
        <button className="btn" disabled={busy} onClick={addManual}>添加</button>
      </div>}
      {options.length>0&&<div className="provider-models">
        <div className="bar wrap">
          <div className="row"><small>{online?'在线模型 '+online.length:'可选模型'} · 已选 {models.length}/50</small>
            {options.length>5&&<button className="link" aria-pressed={onlyChecked} disabled={!models.length} onClick={()=>{limit(!onlyChecked);search('')}}>{onlyChecked?'查看全部':'只看已选'}</button>}
          </div>
          <SearchBox label="搜索模型" value={query} change={search}/>
        </div>
        <div className="scroll">
        {filtered.map(id=>{
          const checked=models.includes(id),isDefault=selected===id
          const source=listed.has(id)?'在线':manual.includes(id)?'手动':online?'待确认':suggestions.includes(id)?'预设':'已保存'
          return <div className="provider-model row" key={id}>
            <label className="row grow"><input type="checkbox" checked={checked} disabled={busy} onChange={()=>update(checked?models.filter(m=>m!==id):[...models,id])}/>
              <span className="ellipsis" title={id}>{id}</span></label>
            <small className={source==='待确认'?'unlisted':''}>{source}</small>
            <button className={'model-star'+(isDefault?' selected':'')} title={'设为默认模型 '+id} aria-label={'设为默认模型 '+id} aria-pressed={isDefault}
              disabled={busy} onClick={()=>update(checked?models:[...models,id],id)}>{isDefault&&'默认'}<Star fill={isDefault?'currentColor':'none'}/></button>
          </div>
        })}
        {!filtered.length&&<p>未找到匹配的模型</p>}
        </div>
      </div>}
      {selected&&<ModelOptions key={selected} models={models} selected={selected} parameters={parameters} disabled={busy}
        change={(id,manual)=>{report(undefined);setParameters(prev=>({...prev,[id]:{...prev[id],manual}}))}}/>}
      {notice&&<Notice good={notice.good}>{notice.text}</Notice>}
      <div className="provider-actions row wrap">
        <button className="btn flat small" disabled={busy} aria-expanded={advanced} onClick={()=>expand(!advanced)}><ChevronDown/>{advanced?'收起设置':'高级设置'}</button>
        {current&&!builtin&&<button className="btn flat negative small" disabled={locked} onClick={()=>submit('delete')}>删除配置</button>}
        <div className="spacer"/>
        {pending==='test'?<button className="btn" onClick={()=>act('pi.stop')}><Spinner/>停止测试</button>
          :<button className="btn" disabled={locked||!ready||!selected} onClick={()=>submit('test')}>测试连接</button>}
        <button className="btn primary" disabled={locked||!ready||!selected||!name.trim()} onClick={()=>submit('save')}>保存并启用</button>
      </div>
    </div>
  </>
}
