"""Collapsed layout, overview range selection and lazy project details."""
import tempfile, time
from pathlib import Path
from desktop import UI, open_edit, saved, key, emit
from patterns import film, item, Service, load, folder
from review_quality import arrange
from review import replacement


def sizes(d):
    with Service(d) as s:
        a,=load(s,[folder()/'long.mp4'])
        f=film('时间线总览',1280,720)
        item(f,a,length=720000)
        for k in range(1500):
            item(f,track=2,textRole='subtitle',start=480*k,length=420,text='总览 · '+str(k+1))
        f['markers']=[dict(at=520000,name='片尾转场')]
        f=s('studio.create',dict(film=f))
    with UI(d,d/'workspace') as w:
        open_edit(w)
        w.wait('query(".viewbox>canvas")?.dataset.frame==="0"',timeout=25)
        initial=w.js("return query('.rail-scroll').clientHeight")
        w.button('全片总览')
        w.see('.overview canvas')
        for width,height in [(860,620),(1280,720),(1420,920)]:
            w.size(width,height)
            info=w.js("""
              const measure=selector=>{const el=query(selector),r=el.getBoundingClientRect();return [Math.round(r.width),Math.round(r.height),el.scrollWidth-el.clientWidth]}
              const clipped=[...document.querySelectorAll('.rail-tools button,.cut-header button,.monitor .m-head button,.monitor-controls button,.bin-tabs button')].filter(el=>{
                 if(!el.getClientRects().length)return false
                 const b=el.getBoundingClientRect()
                 return !el.contains(document.elementFromPoint(b.x+b.width*.5,b.y+b.height*.5))
              }).map(el=>el.title||el.textContent)
              return {rail:measure('.rail-scroll'),canvas:measure('.viewbox>canvas'),tools:measure('.rail-tools'),header:measure('.cut-header'),overview:measure('.overview'),clipped}
            """)
            w.shot(f'overview-{width}')
            emit(case='layout',size=[width,height],**info)
            assert min(info['canvas'][:2])>=80 and info['rail'][1]>=77,info
            assert info['tools'][2]<=2 and info['header'][2]<=2 and not info['clipped'],info
        w.label('总览标记','0')
        w.wait('query(".monitor-range").value==="520000"')
        w.wait('query(".rail-scroll").scrollLeft>30000')
        canvas='.overview canvas'
        width=w.js("return query('.overview canvas').getBoundingClientRect().width")
        w.drag(canvas,-width*.43,0,xf=.68)
        landed=int(w.value('预览进度'))
        assert abs(landed-180000)<1400,landed
        w.wait('Math.abs(query(".rail-scroll").scrollLeft-13500)<600')
        key(w,'f')
        w.see('.mode-cinema')
        key(w,'f')
        w.see('.mode-full')
        w.button('全片总览')
        w.gone('.overview')
        assert abs(w.js("return query('.rail-scroll').clientHeight")-initial)<2
        w.button('工程','.cut-header')
        w.button('展开时间线')
        w.see('.project-summary canvas')
        w.see('.project-summary .link')
        w.shot('project-resume')
        w.click('.project-summary .link')
        w.wait('!!query(".studio-frame.focused")&&query(".monitor-range")?.value===String(arguments[0])',landed)
        assert saved(w,f['id'])['revision']==f['revision']
        w.button('工程','.cut-header')
        w.see('.fm-info')
        p=w.api('studio.open',dict(id=f['id']))
        p['note']='仅由另一编辑窗口修改版本'
        w.api('studio.save',dict(film=p,checkpoint=True))
        w.has('上次位置属于旧版')
        assert not w.js('return !!query(".project-summary .link")')
        emit(case='overview',marker=520000,dragAt=landed,hiddenHeight=initial,zoomMonitor=True,resume=True,stalePositionBlocked=True)
        w.done()


def markers(d):
    with Service(d) as s:
        p=replacement(s,arrange(s))
        cue=p['captionChecks'][0]
    with UI(d,d/'workspace') as w:
        w.ready()
        w.size(1420,920)
        w.dock('projects')
        w.button('展开时间线')
        w.see('[aria-label=待复核镜头]')
        w.shot('project-review')
        w.label('待复核镜头','0')
        w.wait('query(".lane-clip.selected")?.dataset.clip===arguments[0]',p['decisions'][0]['clip'])
        w.button('全片总览')
        w.wait('query(".overview select")?.options.length>3')
        labels=w.js('return Array.from(query(".overview select").options).map(v=>v.label)')
        assert all(any(v.startswith(s) for v in labels) for s in ['待核字幕','质检','换镜']),labels
        assert not any('Agent' in v for v in labels)
        assert w.value('预览进度')=='0'
        pos=next(n for n,v in enumerate(labels[1:]) if v.startswith('待核字幕') and cue['text'] in v)
        w.label('总览标记',str(pos))
        w.wait('query(".lane-clip.selected")?.dataset.clip===arguments[0]',cue['id'])
        assert int(w.value('预览进度'))==cue['start']
        w.shot('overview-review')
        w.label('字幕内容','改动会令旧标记失效')
        assert saved(w,p['film'])['revision']>p['revision']
        ordinary=[v for v in labels[1:] if v.startswith('标记')]
        w.wait('query(".overview select")?.options.length===arguments[0]',len(ordinary)+1)
        assert w.js('return Array.from(query(".overview select").options).slice(1).map(v=>v.label)')==ordinary
        w.wait('query(".overview select").options[0].label.includes("待刷新")')
        emit(case='review-overview',markers=labels[1:],clickedAt=cue['start'],oldMarkersRemoved=True)
        w.done()


if __name__=='__main__':
    for scenario in [sizes,markers]:
        with tempfile.TemporaryDirectory(prefix='tang-overview-') as td:
            scenario(Path(td))
