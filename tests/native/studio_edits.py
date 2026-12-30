"""Editing scenarios with the installed UI, actual save queue and isolated test workspaces."""
from desktop import UI, open_edit, saved, key, emit
from patterns import film, item, uid, Service
import tempfile
from pathlib import Path


def mixed(d):
    f = film('字幕与标题', 960, 540)
    left = item(f, track=2, textRole='subtitle', text='左边', x=-25)
    left['style']['size'] = 8
    title = item(f, track=2, start=1000, textRole='title', text='标题', x=10)
    title['style']['color'] = '#ff6600'
    other = item(f, track=2, start=2000, textRole='text', text='普通文字', x=11)
    peer = item(f, track=2, start=3000, textRole='subtitle', text='另一句', x=12)
    legacy = item(f, track=2, start=4000, text='未标用途句', x=13)
    f['tracks'].append({**f['tracks'][2], 'id':uid(), 'name':'锁定', 'locked':True})
    locked = item(f, track=5, start=5000, textRole='subtitle', text='锁定句', x=14)
    with Service(d) as s:
        f = s('studio.create', dict(film=f))
    with UI(d, d/'workspace') as w:
        open_edit(w)
        w.click('[data-clip="'+left['id']+'"]')
        w.js('query(".lane-clip.text").dispatchEvent(new MouseEvent("dblclick",{bubbles:true}))')
        w.see('[aria-label="字幕内容"]')
        # The previous release has a single, unscoped button. Keep it in the
        # comparison so a regression also fails the value check on disk.
        if w.js('return !!query(".style-scope")'):
            assert w.value('应用范围') == 'current'
            w.label('应用范围','track')
            w.click('.style-scope [aria-label="包含位置"]')
            w.shot('subtitle-scope')
            w.click('.apply-attributes')
        else:
            w.button('应用到同轨字幕')
        result = saved(w,f['id'])
        after = {x['id']:x for x in result['items']}
        before = {x['id']:x for x in f['items']}
        emit(case='scope',titleColor=after[title['id']]['style']['color'], titleX=after[title['id']]['x'],
             peerX=after[peer['id']]['x'],legacyX=after[legacy['id']]['x'])
        for v in (title,other,legacy,locked,left):
            assert before[v['id']] == after[v['id']],v['text']
        assert after[peer['id']]['x'] == -25 and after[peer['id']]['style']['size'] == 8
        key(w,'Control_L','z')
        assert saved(w,f['id'])['items'] == f['items']
        key(w,'Control_L','y')
        assert saved(w,f['id'])['items'] == result['items']
        w.dismiss('studio')
        open_edit(w)
        assert saved(w,f['id'])['items'] == result['items']
        emit(case='scope-undo-redo-reopen',passed=True)
        w.button('字幕','.bin-tabs')
        for include in [False,True]:
            w.label('查找字幕','句')
            w.label('替换为','段')
            w.button('替换全部')
            w.has('替换匹配字幕')
            if include:w.click('.desktop>.shade input[type=checkbox]')
            w.button('替换','.desktop>.shade')
            rows={i['id']:i for i in saved(w,f['id'])['items']}
            assert rows[locked['id']]['text']=='锁定句'
            assert rows[peer['id']]['text']=='另一段'
            assert rows[legacy['id']]['text']==('未标用途段' if include else '未标用途句')
            key(w,'Control_L','z')
            assert saved(w,f['id'])['items']==result['items']
        emit(case='replace',legacyDefaultSkipped=True,legacyConfirmed=True,lockedSkipped=True)
        w.done()


def canvas(d):
    f=film('画布选字', 960, 540)
    f['tracks'].append({**f['tracks'][2], 'id':uid(), 'name':'右侧文字'})
    left=item(f,track=2,textRole='subtitle',text='左边一行\n下行文字',x=-25,angle=27,scale=128,length=4000)
    left['style']['size']=8
    right=item(f,track=5,textRole='subtitle',text='右边',x=25,length=4000)
    right['style']['size']=8
    with Service(d) as s:
        f=s('studio.create',dict(film=f))
    with UI(d,d/'workspace') as w:
        open_edit(w)
        def exact():
            w.wait('query(".viewbox canvas")?.dataset.frame==="0"',timeout=10)
        def choose(x):
            w.js("""
                const el=query('.viewbox canvas'),r=el.getBoundingClientRect()
                el.dispatchEvent(new MouseEvent('dblclick',{bubbles:true,clientX:r.left+r.width*arguments[0],clientY:r.top+r.height*.5}))
            """,x)
            return w.js('return query(".lane-clip.selected")?.dataset.clip||null')
        exact()
        assert choose(.25)==left['id']
        w.wait('query(".cue-list .selected")?.dataset.cue===arguments[0]',left['id'])
        assert w.value('字幕内容')==left['text']
        w.wait('document.querySelector(".canvas-outline polygon").getAttribute("points").length>0')
        assert w.js("""const a=query('.viewbox canvas').getBoundingClientRect(),b=query('.canvas-outline').getBoundingClientRect()
          const rim=query('.canvas-outline'),edges=Array.from(rim.querySelectorAll('polygon'))
          return Math.abs(a.width-b.width)<2&&Math.abs(a.height-b.height)<2&&getComputedStyle(rim).filter==='none'
            &&edges.length===2&&edges[0].getAttribute('points')===edges[1].getAttribute('points')""")
        w.shot('canvas-selection')
        assert choose(.50)==None
        w.wait("Array.from(document.querySelectorAll('.canvas-outline polygon')).every(p=>!p.getAttribute('points'))")
        assert choose(.75)==right['id']
        emit(case='hit',rotated=27,scale=128,multiline=True,left=True,right=True,blank=True)
        def gesture(end,abort='',origin=.75):
            w.js("""
              const el=query('.viewbox canvas'),r=el.getBoundingClientRect(),x=r.left+arguments[2]*r.width,y=r.top+.5*r.height
              const send=(node,type,step)=>node.dispatchEvent(new PointerEvent(type,{bubbles:true,pointerId:4,clientX:x+step*r.width,clientY:y,button:0}))
              send(el,'pointerdown',0)
              for(let i=0;i<25;i++)send(window,'pointermove',i/200)
              if(arguments[1]==='esc')window.dispatchEvent(new KeyboardEvent('keydown',{bubbles:true,key:'Escape'}))
              if(arguments[1]==='blur')window.dispatchEvent(new Event('blur'))
              if(arguments[1]==='cancel')send(window,'pointercancel',0)
              send(window,'pointerup',arguments[0])
            """,end,abort,origin)
        for cancel in ('esc','blur','cancel'):
            gesture(-.12,cancel)
            assert saved(w,f['id'])['revision']==f['revision']
        gesture(-.12)
        out=saved(w,f['id'])
        assert out['revision']==f['revision']+1 and abs(out['items'][1]['x']-13)<.35,out['revision']
        exact()
        gesture(.06,origin=.63)
        again=saved(w,f['id'])
        assert again['revision']==out['revision']+1 and abs(again['items'][1]['x']-19)<.35
        key(w,'Control_L','z')
        assert saved(w,f['id'])['items']==out['items']
        key(w,'Control_L','z')
        assert saved(w,f['id'])['items']==f['items']
        emit(case='drag',moves=25,commitsPerDrag=1,reversal=True,independentUndos=2,cancel=3)
        w.done()

def review_link(d):
    from review_quality import arrange
    with Service(d) as s:
        from review import replacement
        p=replacement(s,arrange(s))
        cue=p['captionChecks'][0]
    with UI(d,d/'workspace') as w:
        w.ready()
        w.size(1420,960)
        w.dock('produce')
        w.click('[data-production="'+p['id']+'"]')
        w.see('.pd-shot .pd-to-edit')
        w.click('.pd-source .pd-to-edit')
        w.see('.studio-frame.focused .save-stamp')
        w.wait('query(".lane-clip.selected")?.dataset.clip===arguments[0]',cue['id'])
        assert int(w.value('预览进度'))==cue['start']
        assert w.value('字幕内容')==cue['text']
        w.label('字幕内容','已修改的字幕')
        rev=saved(w,p['film'])['revision']
        assert rev>p['revision']
        w.button('返回审片')
        w.wait('!!query(".pd-source .pd-to-edit") && document.body.innerText.includes("已修改的字幕") && query(".pd-review header small").textContent.includes("v"+arguments[0])',rev,timeout=40)
        w.wait('Math.abs(query(".pd-player video")?.currentTime-arguments[0]/1000)<.04',cue['start'],timeout=10)
        w.shot('return-to-review')
        w.click('.pd-shot .pd-to-edit')
        w.wait('query(".lane-clip.selected")?.dataset.clip===arguments[0]',p['decisions'][0]['clip'])
        w.button('返回审片')
        w.see('.pd-review')
        if not w.js('return query(".pd-checks").open'):w.click('.pd-checks summary')
        w.click('[data-issue=black] .pd-to-edit')
        w.wait('query(".monitor-range")?.value==="1000"')
        assert not w.js('return !!query(".lane-clip.selected")')
        w.done()
        emit(case='review-jump',caption=cue['start'],shot=True,black=1000,oldRevision=p['revision'],revision=rev)


if __name__ == '__main__':
    for scenario in (mixed, review_link, canvas,):
        with tempfile.TemporaryDirectory(prefix='tang-edits-') as root:
            scenario(Path(root))
