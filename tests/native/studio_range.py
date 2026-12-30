"""Exercise the real bin, cut keyboard routing, save queue and encoded frames."""
import tempfile
from pathlib import Path
from desktop import UI, open_edit, saved, key, emit
from patterns import film, load, codes, Service, folder, until


def run(d):
    with Service(d) as s:
        a,b=load(s,[folder()/'gop.mp4',folder()/'vfr.mp4'])
        f=s('studio.create',dict(film=film('四种选段入口',640,360)))
    with UI(d,d/'workspace') as w:
        open_edit(w)
        card='[data-bin="'+a['id']+'"]'
        selection=card+' .choose-range'
        w.click(selection)
        w.label('素材定位滑块',4320)
        key(w,'i')
        w.label('素材定位滑块',6320)
        key(w,'o')
        assert [w.value(k) for k in ('入点','出点')]==['00:00:04.320','00:00:06.320']
        w.shot('source-selection')
        w.label('入点手柄',3880)
        assert w.value('入点')=='00:00:03.880'
        w.label('入点','4.32')
        w.js('document.activeElement.blur()')
        w.wait('query("[aria-label=入点手柄]").value==="4320"')
        w.button('返回素材列表')
        w.click('[data-bin="'+b['id']+'"] .choose-range')
        assert w.value('入点')=='00:00:00.000'
        w.label('出点手柄',1000)
        w.button('返回素材列表')
        w.click(selection)
        assert w.value('入点')=='00:00:04.320'
        w.button('返回素材列表')
        def check(n):
            w.wait('document.querySelectorAll(".lane-clip.video").length===arguments[0]',n,timeout=5)
            view=saved(w,f['id'])
            vals=[[i['start'],i['length'],i['offset']] for i in view['items']]
            assert vals==[[v*2000,2000,4320] for v in range(n)],vals
            return view
        w.click(card+' .bin-preview button:not(.choose-range)')
        check(1)
        w.js("query(arguments[0]).dispatchEvent(new MouseEvent('dblclick',{bubbles:true}))",card)
        check(2)
        def drop(target,offset):
            dx,dy=w.js("""const a=query(arguments[0]).getBoundingClientRect(),b=query(arguments[1]).getBoundingClientRect()
              return [b.x+(arguments[2]||b.width/2)-a.x-a.width*.35,b.y+b.height*.5-a.y-a.height*.59]""",card,target,offset)
            w.drag(card,dx,dy,xf=.35,yf=.59)
        key(w,'End')
        drop('.viewbox',0)
        check(3)
        drop('.rail-row.video .track-body',6*76)
        all_four=check(4)
        emit(case='bin',entries=['plus','double-click','canvas','track'],ranges=[[i['offset'],i['length']] for i in all_four['items']])
        w.label('预览进度',6800)
        w.js("""const box=query('.bin-search input')
        box.focus()
        for(const k of ['q','w'])box.dispatchEvent(new KeyboardEvent('keydown',{bubbles:true,key:k}))
        box.blur()
        window.dispatchEvent(new KeyboardEvent('keydown',{bubbles:true,key:'q',isComposing:true}))
        """)
        assert check(4)['revision']==all_four['revision']
        key(w,'q')
        left=saved(w,f['id'])['items'][-1]
        assert [left['start'],left['offset'],left['length']]==[6800,5120,1200],left
        key(w,'Control_L','z')
        assert check(4)['items']==all_four['items']
        key(w,'w')
        right=saved(w,f['id'])['items'][-1]
        assert [right['start'],right['offset'],right['length']]==[6000,4320,800],right
        key(w,'Control_L','z')
        assert check(4)['items']==all_four['items']
        w.click(selection)
        w.button('清除选段')
        w.button('添加全部')
        assert saved(w,f['id'])['items'][-1]['length']==a['duration']
        key(w,'Control_L','z')
        final=check(4)
        emit(case='trim',left=left['length'],right=right['length'],undo=True,focusAndIme=True,clear=True)
        pid=w.api("video.info")["pid"]
        w.done()
    until(lambda:not Path(f"/proc/{pid}/exe").exists(),timeout=16,delay=.25)
    with Service(d,init=False) as s:
        assert s('studio.open',dict(id=f['id']))['items']==all_four['items']
        job=s('export_film',dict(id=f['id'],revision=final['revision'],settings={'device':'cpu'}),True)
        frames=codes(job['path'])
        assert frames==list(range(108,158))*4,frames
        emit(case='range-export',count=len(frames),firstLast=[[frames[k],frames[k+49]] for k in range(0,200,50)],exact=200)


if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='tang-range-') as td:
        run(Path(td))
