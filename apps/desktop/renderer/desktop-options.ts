import {useCallback,useEffect,useRef,useState} from 'react'
import type {AppName,Context,DesktopPreferences,Preference} from './common'

// The numeric shortcuts keep their original meaning when the Dock is reordered.
export const tools:AppName[]=['agent','download','library','editor','studio','projects','analyze','batch']
const pinned:AppName[]=[...tools,'produce']
export const dockSizeRange={min:28,max:76}
export const dockZoomRange={min:100,max:160}
export const dockDefaults={
  dockSize:50,dockMagnification:130,dockPosition:'bottom',dockAutoHide:false,dockIndicators:true,dockOrder:pinned
} as const
export const defaults:DesktopPreferences={
  shortcuts:true,desktopComposer:true,wallpaperClick:true,titleBarAction:'fill',...dockDefaults
}
type Changes=Partial<DesktopPreferences>
function readOptions(p:Preference|undefined):DesktopPreferences{
  const options={...defaults}
  if(!p)return options
  for(const key of ['shortcuts','desktopComposer','wallpaperClick','dockAutoHide','dockIndicators'] as const){
    if(typeof p[key]==='boolean')options[key]=p[key]
  }
  if(p.dockPosition==='left'||p.dockPosition==='right')options.dockPosition=p.dockPosition
  if(p.titleBarAction==='minimize'||p.titleBarAction==='none')options.titleBarAction=p.titleBarAction
  for(const [key,range] of [['dockSize',dockSizeRange],['dockMagnification',dockZoomRange]] as const){
    const value=p[key]
    if(value!==undefined&&Number.isInteger(value)&&value>=range.min&&value<=range.max)options[key]=value
  }
  if(Array.isArray(p.dockOrder)){
    const known=p.dockOrder.filter(name=>pinned.includes(name as AppName))
    options.dockOrder=[...new Set([...known,...pinned])]
  }
  return options
}

export function useDesktopOptions(prefs:Preference|undefined,act:Context['act']){
  const [draft,preview]=useState<Changes>({})
  const pending=useRef<Changes>({}),timer=useRef(0),writing=useRef<Promise<unknown>>(undefined)
  // Preview drags locally. Merge concurrent changes and let the native preference
  // writer finish each batch before starting the next one.
  const flush=useCallback(async()=>{
    clearTimeout(timer.current)
    // A close request must wait for the in-flight batch and any later drag.
    while(writing.current||Object.keys(pending.current).length){
      if(writing.current){await writing.current;continue}
      const changes=pending.current
      pending.current={}
      writing.current=act('prefs',changes)
      try{await writing.current}
      finally{writing.current=undefined;preview(pending.current)}
    }
  },[act])
  useEffect(()=>()=>clearTimeout(timer.current),[])
  const change=useCallback((patch:Changes,continuous=false)=>{
    pending.current={...pending.current,...patch}
    preview(old=>({...old,...patch}))
    clearTimeout(timer.current)
    if(continuous)timer.current=window.setTimeout(flush,200)
    else void flush()
  },[flush])
  return {options:{...readOptions(prefs),...draft},change,flush}
}
