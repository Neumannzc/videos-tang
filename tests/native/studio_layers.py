"""Portrait timeline, keyframe edits, overlap and disposal of an in-flight drag."""
from pathlib import Path
import tempfile
from desktop import UI, open_edit, saved, key, emit
from patterns import film, item, uid, Service


def create(s):
    alt=film('第二个画布',360,640)
    item(alt,track=2,length=4000,textRole='subtitle',text='另')
    other=s('studio.create',dict(film=alt))
    f=film('竖屏与关键帧',360,640)
    f['tracks'].append({**f['tracks'][2],'id':uid(),'name':'上层'})
    f['tracks'].append({**f['tracks'][2],'id':uid(),'name':'透明'})
    def pose(at,x):
        return dict(at=at,x=x,y=0,scale=100,angle=0,gain=100,opacity=100,ease='linear')
    bottom=item(f,track=2,textRole='subtitle',text='甲',length=8000,keys=[pose(0,-26),pose(2000,26)])
    top=item(f,track=5,textRole='subtitle',text='乙',x=26,start=3000,length=5000)
    invisible=item(f,track=6,textRole='subtitle',text='丙',opacity=0,x=26,length=8000)
    for i in (bottom,top,invisible):i['style'].update(size=6,box=65,stroke=0)
    return s('studio.create',dict(film=f)),other


def run(d):
    with Service(d) as s:f,alt=create(s)
    left,over,transparent=f['items']
    with UI(d,d/'workspace') as w:
        open_edit(w)
        def exact(ms):
            w.wait('query(".viewbox>canvas")?.dataset.frame===String(arguments[0])',ms//40,timeout=18)
        def seek(ms):
            w.label('预览进度',ms)
            exact(ms)
        def pick(x):
            w.js("""
              const c=query('.viewbox>canvas'), r=c.getBoundingClientRect()
              c.dispatchEvent(new MouseEvent('dblclick',{clientX:r.left+r.width*arguments[0],clientY:r.top+r.height*.5,bubbles:true}))
            """,x)
            return w.js('return query(".lane-clip.selected")?.dataset.clip||null')
        def drag(x,dx=None):
            w.js("""
              const c=query('.viewbox>canvas'),r=c.getBoundingClientRect()
              const start=r.x+arguments[0]*r.width
              const send=(type,dx)=>(type==='pointerdown'?c:window).dispatchEvent(new PointerEvent(type,{
                pointerId:12,clientX:start+dx*r.width,clientY:r.y+r.height/2,button:0,bubbles:true}))
              send('pointerdown',0);send('pointermove',-.11)
              window.finishGesture=()=>send('pointerup',.12)
              if(arguments[1]!=null)send('pointerup',arguments[1])
            """,x,dx)
        exact(0)
        assert pick(.24)==left['id']
        seek(1000)
        assert pick(.24)==None and pick(.5)==left['id']
        drag(.50,.08)
        edited=saved(w,f['id'])
        keys=edited['items'][0]['keys']
        assert len(keys)==3 and keys[0::2]==left['keys'] and keys[1]['at']==1000 and abs(keys[1]['x']-8)<.55,keys
        key(w,'Control_L','z')
        assert saved(w,f['id'])['items']==f['items']
        seek(2400)
        assert pick(.24)==None and pick(.76)==left['id']
        seek(3200)
        assert pick(.76)==over['id']
        scope='[data-track="'+over['track']+'"]'
        w.button('锁定轨道',scope)
        saved(w,f['id'])
        exact(3200)
        assert pick(.76)==None
        w.button('隐藏轨道',scope)
        saved(w,f['id'])
        exact(3200)
        assert pick(.76)==left['id']
        key(w,'Control_L','z')
        key(w,'Control_L','z')
        assert saved(w,f['id'])['tracks']==f['tracks']
        seek(3200)
        assert pick(.24)==None
        # No object is selected. Even empty points would invalidate WebKit's
        # canvas overlay on each frame. A stationary outline must stay idle.
        w.wait("Array.from(document.querySelectorAll('.canvas-outline polygon')).every(p=>p.getAttribute('points')==='')")
        w.js("""
          window.outlineChanges=0
          window.outlineWatch=new MutationObserver(rows=>outlineChanges+=rows.length)
          outlineWatch.observe(query('.canvas-outline'),{attributes:true,subtree:true,attributeFilter:['points']})
        """)
        w.button('播放 空格')
        w.wait('+query(".monitor-range").value>3600')
        assert w.js('outlineWatch.disconnect();return outlineChanges')==0
        emit(case='idle-outline',emptyMutations=0)
        assert pick(.76)==over['id']
        w.wait('!!btn("播放 空格")')
        emit(case='layers',portrait=True,transparentIgnored=True,overlap=True,lockedBlocked=True,hiddenIgnored=True,
             playback=True,newKey=keys[1]['at'],undo=True)
        seek(3200)
        before=saved(w,f['id'])
        drag(.76)
        w.button('工程','.cut-header')
        w.click('.fm-thumb[title="第二个画布"]')
        w.button('打开工程')
        w.see('[data-clip="'+alt['items'][0]['id']+'"]')
        w.js('finishGesture()')
        assert saved(w,f['id'])==before
        exact(0)
        assert pick(.50)==alt['items'][0]['id']
        drag(.50)
        w.dismiss('studio')
        w.js('finishGesture()')
        assert w.api('studio.open',dict(id=alt['id']))==alt
        emit(case='drag-interruption',switchedProjectNoWrite=True,closedEditorNoWrite=True)
        w.done()


if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='tang-layers-') as td:run(Path(td))
