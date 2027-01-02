#!/usr/bin/env python3
"""Run from the project root under private xvfb-run, using system python3."""
import json, pathlib, re, subprocess, sys, os, math, statistics
if not __debug__:
    raise SystemExit('界面测试需要启用断言，请关闭 Python 优化模式。')
if os.environ.get("TANG_PRIVATE_XVFB")!="1" or not os.environ.get("DISPLAY","").startswith(":"):
    raise SystemExit('请在专用 Xvfb 中运行界面测试。')
import gi
gi.require_version("Gtk", "3.0")
gi.require_version("WebKit2", "4.1")
from gi.repository import WebKit2, Gtk, GLib

# Production components, isolated WebKit and test-only persistence. No source overrides.
build = r"""
import * as esbuild from 'esbuild';
import fs from 'node:fs';
const entry = fs.readFileSync(0,'utf8');
const build = await esbuild.build({
  stdin:{contents:entry,loader:'tsx',resolveDir:process.cwd()},
  bundle:true,write:false,minify:true,jsx:'automatic',define:{'process.env.NODE_ENV':'"production"'},
});
process.stdout.write(build.outputFiles[0].contents);
"""
entry = r"""
import {createRoot} from 'react-dom/client'
import {flushSync} from 'react-dom'
import {Studio} from './apps/desktop/renderer/common'
import {Cut,useCut} from './apps/desktop/renderer/studio/cut'
import {Tracks} from './apps/desktop/renderer/studio/tracks'
import {Monitor} from './apps/desktop/renderer/studio/monitor'
import {Inspector} from './apps/desktop/renderer/studio/inspector'
import {project,newItem} from './packages/studio/model'
const ctx={app:'studio',data:{},lib:{jobs:[],assets:[]},toast:msg=>window.message=msg}
const root=createRoot(document.getElementById('root'))
let c
function Test(){
  c=useCut({seq:1,id:'test'})
  return c.loading ? null : <Cut.Provider value={c}>{window.showViews&&<div className="cut-upper" style={{height:'300px'}}><aside/><Monitor/><Inspector/></div>}<Tracks record={()=>{}}/></Cut.Provider>
}
const wait=()=>new Promise(r=>setTimeout(r,18))
const read=()=>document.querySelector('.needle').getBoundingClientRect().left
const run=async()=>{
  window.film=project('对照')
  root.render(<Studio.Provider value={ctx}><Test/></Studio.Provider>)
  for(let n=0;n<100 && (!c||c.loading);n++)await wait()
  if(!c||c.loading||c.failure)throw Error('test setup failed')
  await wait()
  const out={}
  window.showViews=true
  flushSync(()=>c.ready(window.film))
  await wait()
  const el=document.querySelector('canvas')
  const rect=el.getBoundingClientRect()
  if(rect.width<100)throw Error("canvas hidden")
  const mode="production"
  out.cases=[]
  const pointer=(where,type,dx)=>flushSync(()=>where.dispatchEvent(new PointerEvent(type,{bubbles:true,clientX:rect.left+rect.width*(.5+dx),clientY:rect.top+rect.height*.5,button:0,pointerId:2})))
  const film=project('时间线')
  for(let n=0;n<1500;n++){
    const it=newItem(film.tracks[2].id,n*2000,1800)
    it.text=it.name='文字测试 '+n
    it.textRole='subtitle'
    film.items.push(it)
  }
  const scroller=document.querySelector('.rail-scroll')
  for(let r=0;r<4;r++){
    {
      flushSync(()=>c.ready(film))
      flushSync(()=>c.pick(film.items[0],true))
      await wait();await wait()
      const count=document.querySelectorAll('.lane-clip').length
      const t=performance.now()
      for(let j=0;j<24;j++){flushSync(()=>c.time(j*35));read()}
      const moves=(performance.now()-t)/24
      await wait()
      window.saveCount=0
      pointer(el,'pointerdown',0)
      const times=[],raf=[]
      let last
      for(let j=0;j<25;j++){
        const now=await new Promise(resolve=>requestAnimationFrame(resolve))
        if(j)raf.push(now-last)
        last=now
        const t=performance.now()
        pointer(window,'pointermove',.2*(j+1)/25)
        read()
        times.push(performance.now()-t)
      }
      const tu=performance.now()
      pointer(window,'pointerup',.2)
      read()
      const up=performance.now()-tu
      await wait();await wait()
      const x=c.current.x,saves=window.saveCount
      flushSync(()=>c.undo());await wait()
      const restored=c.current.x
      if(Math.abs(x-20)>.45||restored!==0)throw Error('drag failure '+JSON.stringify({x,restored,mode}))
      out.cases.push({mode,r,count,moves,times,raf,up,x,saves,restored})
    }
  }
  flushSync(()=>c.ready(film))
  const two=[film.items[0].id,film.items.at(-1).id]
  flushSync(()=>c.select(two))
  const first=()=>!!document.querySelector('[data-clip="'+two[0]+'"][aria-pressed=true]')
  const last=()=>!!document.querySelector('[data-clip="'+two[1]+'"][aria-pressed=true]')
  scroller.scrollLeft=scroller.scrollWidth
  await wait();await wait();await wait()
  out.endSelection=[first(),last(),c.sel.length]
  scroller.scrollLeft=0
  await wait();await wait();await wait()
  out.beginSelection=[first(),last(),c.sel.length]
  window.report=JSON.stringify(out);document.title='OK'
}
run().catch(e=>document.title='ERR'+String(e)+' '+e.stack)
"""
js=subprocess.run(['node','--input-type=module','-e',build],input=entry,capture_output=True,text=True)
if js.returncode:
    sys.exit(js.stderr)
src=pathlib.Path('apps/desktop/renderer')
css='\n'.join(re.sub(r'@import [^;]+;', '', (src/path).read_text()) for path in ('style.css','studio/studio.css'))
html="""<!doctype html><meta charset=utf-8><style>"""+css+"""
#root{width:1200px;height:504px;display:flex;flex-direction:column}
</style><div id="root" class="cut-app studio-frame"></div><script>
window.onerror=msg=>document.title='ERR'+msg
window.tang={call:async (method,args)=>{
  if(method==='studio.open') return window.film
  if(method==='studio.save') window.saveCount++
  if(method==='studio.save') return {revision:args.film.revision+1,updated:Date.now()}
  throw Error(method)
}}
</script><script>"""+js.stdout.replace('</script>',r'<\/script>')+'</script>'
win=Gtk.Window()
win.set_default_size(1280,650)
view=WebKit2.WebView.new_with_context(WebKit2.WebContext.new_ephemeral())
win.add(view)
passed=False
def result(view,prop):
    global passed
    title=view.get_title() or ''
    if title.startswith('OK'):
        def report(w,res):
            global passed
            raw=w.evaluate_javascript_finish(res).to_string()
            data=json.loads(raw)
            cases=data['cases']
            samples=sorted(float(v) for row in cases for v in row['times'])
            data['summary']={
                'updateMedian':statistics.median(row['moves'] for row in cases),
                'eventMedian':statistics.median(samples),
                'eventP95':samples[math.ceil(len(samples)*.95)-1],
                'eventMax':samples[-1],
                'upMedian':statistics.median(row['up'] for row in cases),
                'upMax':max(row['up'] for row in cases),
                'counts':[row['count'] for row in cases],
                'saves':[row['saves'] for row in cases],
            }
            print(json.dumps({'webkit':[WebKit2.get_major_version(),WebKit2.get_minor_version(),WebKit2.get_micro_version()],'runs':data},separators=(',',':')))
            passed=('--baseline' in sys.argv or (
                all(row['count']<40 and row['saves']==1 for row in cases)
                and data['beginSelection']==[True,False,2] and data['endSelection']==[False,True,2]))
            Gtk.main_quit()
        view.evaluate_javascript('window.report',-1,None,None,None,report)
        return
    elif title.startswith('ERR'):
        print(title,file=sys.stderr)
    else:
        return
    Gtk.main_quit()
view.connect('notify::title',result)
view.connect('web-process-terminated',lambda *args:Gtk.main_quit())
win.show_all()
view.load_html(html,'file:///tmp/')
GLib.timeout_add_seconds(85,Gtk.main_quit)
Gtk.main()
sys.exit(0 if passed else 1)
