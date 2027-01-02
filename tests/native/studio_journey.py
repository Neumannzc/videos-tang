"""A reviewed shot at the far end of 1,500 subtitles, with an unrelated editor open."""
from pathlib import Path
import tempfile,math
from desktop import UI,open_edit,saved,key,emit
from patterns import Service,item,film
from review import inputs,make,refresh


def arrange(s):
    p=make(s,inputs(s,['第三幕','备选']))
    f=s('studio.open',dict(id=p['film']))
    clip=f['items'][0]
    clip['start']=60000
    # Leave a single cue in the shot under review and force both virtual
    # windows to scroll on arrival. The preceding cues are one frame each.
    for n in range(1499):
        item(f,track=2,start=40*n,length=40,text='第 %d 句'%(n+1),textRole='subtitle',y=26)
    target=item(f,track=2,start=60080,length=800,text='第 1500 句待核字幕',textRole='subtitle',y=24)
    title=item(f,track=2,start=61120,length=440,text='署名',textRole='title',x=10)
    title['style']['color']='#ff6600'
    p=refresh(s,p,f)
    assert p['state']=='review' and p['captionReview']==[target['id']]
    return p,target,title


def drag(w,dx):
    w.js("""
        const canvas=query('.viewbox>canvas'),r=canvas.getBoundingClientRect()
        const send=(type,step)=> (type==='pointerdown'?canvas:window).dispatchEvent(new PointerEvent(type,{
          pointerId:35,bubbles:true,button:0,clientX:r.x+r.width*(.5+step),clientY:r.y+.74*r.height}))
        send('pointerdown',0)
        for(let i=0;i<25;i++)send('pointermove',i/250)
        send('pointerup',arguments[0])
    """,dx)


def run(d):
    with Service(d) as s:
        p,cue,title=arrange(s)
        other=film('正在编辑的另一个工程')
        item(other,track=2,textRole='subtitle',text='上次编辑')
        other=s('studio.create',dict(film=other))
    with UI(d,d/'workspace') as w:
        open_edit(w)
        key(w,'Control_L','t')
        w.label('字幕内容','切换前最后一次编辑')
        w.dock('produce')
        w.click('[data-production="'+p['id']+'"]')
        w.see('.pd-source .pd-to-edit')
        w.button('已核对','.pd-source')
        w.has('待核对 0 / 1')
        w.js('const row=document.querySelector(".pd-source .pd-to-edit");row.closest("details").open=true')
        w.click('.pd-source .pd-to-edit')
        w.wait('query(".lane-clip.selected")?.dataset.clip===arguments[0]',cue['id'])
        w.wait('query(".cue-list .selected")?.dataset.cue===arguments[0]',cue['id'])
        visibleFrame=math.ceil(cue['start']*30/1000)
        assert int(w.value('预览进度'))==round(visibleFrame*1000/30) and w.value('字幕内容')==cue['text']
        assert any(i['text']=='切换前最后一次编辑' for i in w.api('studio.open',dict(id=other['id']))['items'])
        def exact():
            w.wait('query(".viewbox>canvas").dataset.frame===arguments[0]',str(visibleFrame),timeout=35)
        def target(doc):return next(i for i in doc['items'] if i['id']==cue['id'])
        exact()
        w.shot('journey-1500')
        drag(w,-.11)
        after=saved(w,p['film'],p['revision']+1)
        assert after['revision']==p['revision']+1 and abs(target(after)['x']+11)<.2
        key(w,'Control_L','z')
        undo=saved(w,p['film'],after['revision']+1)
        assert target(undo)['x']==cue['x']
        exact()
        drag(w,.09)
        w.label('字幕内容','第 1500 句已修正')
        # No wait before returning. The transition must flush the final change.
        w.button('返回审片')
        w.wait('!!query(".pd-source .pd-to-edit")&&document.body.innerText.includes("第 1500 句已修正")',timeout=100)
        w.wait('Math.abs(query(".pd-player video")?.currentTime-60.08)<.05',timeout=20)
        doc=w.api('studio.open',dict(id=p['film']))
        changed=w.api('video.production_status',dict(id=p['id']))
        assert changed['revision']==doc['revision']>undo['revision']
        assert changed['captionReview']==[cue['id']] and not changed['captionChecks'][0]['checked']
        assert not changed.get('approved') and changed['preview']['revision']==doc['revision']
        assert abs(target(doc)['x']-9)<.2 and target(doc)['text']=='第 1500 句已修正'
        assert next(i for i in doc['items'] if i['id']==title['id'])==title
        w.shot('journey-return')
        emit(case='review-roundtrip',captions=1500,cueStart=cue['start'],selectedAt=round(visibleFrame*1000/30),revision=p['revision'],newRevision=doc['revision'],
             checkedReset=True,titlePreserved=True,priorProjectSaved=True,undo=True,finalPosition=target(doc)['x'])
        # Save a competing revision through the engine. Returning to review
        # must stop at the unsaved editor, without discarding its changes.
        w.click('.pd-source .pd-to-edit')
        w.wait('query(".cue-list .selected")?.dataset.cue===arguments[0]',cue['id'])
        external=w.api('studio.save',dict(film={**doc,'name':'保留外部版本'}))
        w.label('字幕内容','冲突中保留的输入')
        w.wait('query(".save-stamp")?.innerText.includes("保存失败")')
        w.button('返回审片')
        w.has('当前工程尚未保存')
        assert w.value('字幕内容')=='冲突中保留的输入'
        assert w.js('return !!query(".studio-frame.focused")')
        actual=w.api('studio.open',dict(id=p['film']))
        assert actual['name']=='保留外部版本' and actual['revision']==external['revision']
        assert target(actual)['text']=='第 1500 句已修正'
        w.button('另存工程副本','.studio-frame')
        w.select('.desktop>.shade input','保留本地输入')
        w.button('另存','.desktop>.shade')
        w.wait('query(".film-name strong")?.textContent==="保留本地输入"')
        copy=next(row for row in w.api('studio.list') if row['name']=='保留本地输入')
        assert copy['id']!=p['film']
        clone=w.api('studio.open',dict(id=copy['id']))
        assert any(i['text']=='冲突中保留的输入' for i in clone['items'])
        assert not w.js('return !!btn("返回审片")')
        w.dock('produce')
        w.wait('!!query(".pd-review")&&!query(".pd-source .pd-to-edit")')
        assert w.js('return btn("确认并导出").disabled')
        emit(case='save-conflict',returnBlocked=True,externalKept=True,localCopy=True,oldLinksDisabled=True)
        w.done()


if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='tang-journey-') as td:run(Path(td))
