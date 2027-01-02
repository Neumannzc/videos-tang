"""Proofreading, Pango warnings, serialized cues and cross-project styles."""
from pathlib import Path
import tempfile
from desktop import UI, open_edit, saved, key, emit
from desktop_shell import click as pointer_click
from patterns import film, item, Service, ff, until, load, fixture


def focus(w,obj):
    w.js("query(arguments[0]).dispatchEvent(new MouseEvent('dblclick',{bubbles:true}))",'[data-clip="'+obj['id']+'"]')
    w.wait('query(".lane-clip.selected")?.dataset.clip===arguments[0]',obj['id'])


def toggle_style(w,selector,checked):
    # Exercise the visible control and wait for its state before applying.
    w.wait("query(arguments[0])?.checked===!arguments[1]",selector,checked,timeout=3)
    w.js("query(arguments[0]).scrollIntoView({block:'center',behavior:'instant'})",selector)
    pointer_click(w,selector)
    w.wait("query(arguments[0])?.checked===arguments[1]",selector,checked,timeout=3)


def space_on(w,selector,condition):
    # Keep the actual control focused. The timeline shortcut must not intercept Space.
    w.js("query(arguments[0]).focus()",selector)
    w.wait("document.activeElement===query(arguments[0])",selector,timeout=3)
    w.x.key('space')
    w.wait(condition,selector,timeout=3)
    assert w.js('return query(".play-main").title')=='播放 空格'


def mask(path,at):
    plane=ff(*(['-ss',str(at/1000)] if at else []),'-i',path,'-frames:v','1','-vf','format=gray','-f','rawvideo','pipe:1')
    return {k for k,v in enumerate(plane) if v>128}


def bilingual(d):
    with Service(d) as s:
        f=film('双语逐句校对',360,640)
        a=item(f,track=2,textRole='subtitle',text='抬头看',start=0,length=840,y=29)
        item(f,track=2,textRole='title',text='标题',start=840,length=240)
        item(f,track=2,textRole='text',text='注释',start=1080,length=400)
        b=item(f,track=2,textRole='subtitle',text='茶水慢慢凉了',start=1480,length=840,y=40)
        f=s('studio.create',dict(film=f))
    with UI(d,d/'workspace') as w:
        open_edit(w)
        focus(w,a)
        w.button('双语校对')
        assert w.value('原文')=='抬头看'
        w.label('译文','Look up')
        w.wait('query(".text-layout")?.dataset.lines==="2"')
        assert w.js('return query(".text-layout").dataset.missing')=='0'
        w.shot('bilingual')
        w.button('下一句')
        w.wait('query(".lane-clip.selected")?.dataset.clip===arguments[0]',b['id'])
        assert w.value('原文')==b['text']
        w.label('译文','Unknown \u0378')
        w.wait('Number(query(".text-layout")?.dataset.missing)>0')
        w.shot('missing-glyph')
        # Text metrics arrive asynchronously. The controls underneath the
        # proofreader must stay put both while waiting and after reflow.
        w.js("""
          const panel=query('.proofread')
          window.proofHeights=[panel.offsetHeight]
          window.proofObserver=new MutationObserver(()=>proofHeights.push(panel.offsetHeight))
          proofObserver.observe(panel,{childList:true,subtree:true,characterData:true})
        """)
        line='The tea slowly cooled as the light faded.'
        w.label('译文',line)
        w.wait('Number(query(".text-layout")?.dataset.lines)>2 && query(".text-layout").dataset.missing==="0"')
        notice=w.js('return query(".text-layout").innerText')
        assert '边缘' in notice or '超出' in notice,notice
        w.shot('long-bilingual')
        heights=w.js("proofObserver.disconnect();return [...proofHeights,query('.proofread').offsetHeight]")
        assert len(heights)>2 and min(heights)==max(heights)>0,heights
        lines=int(w.js('return query(".text-layout").dataset.lines'))
        w.button('上一句')
        assert w.value('译文')=='Look up'
        out=saved(w,f['id'])
        timings=lambda p:[[i['id'],i['start'],i['length'],i['textRole']] for i in p['items']]
        assert timings(out)==timings(f)
        assert [i['text'] for i in out['items']]==['抬头看\nLook up','标题','注释',b['text']+'\n'+line]
        sub=d/'dual.srt'
        w.button('导出字幕')
        w.x.path('导出字幕',sub,True)
        until(sub.is_file,timeout=10)
        content=sub.read_text().replace('\r','')
        assert '抬头看\nLook up' in content and b['text']+'\n'+line in content,content
        assert '标题' not in content and '注释' not in content
        assert '00:00:01,480 --> 00:00:02,320' in content
        pid=w.api('video.info')['pid']
        w.done()
    until(lambda:not Path(f'/proc/{pid}/exe').exists(),timeout=16,delay=.25)
    with Service(d,init=False) as s:
        f=s('studio.open',dict(id=f['id']))
        assert out['items']==f['items']
        video=s('export_film',dict(id=f['id'],revision=f['revision'],settings={'device':'cpu'}),True)
        agreement=[]
        for at in (0,1480):
            still=s('studio.scrub',dict(film=f,at=at,resolution=960))
            image=s('file',dict(kind='scrub',id=still['id']))
            preview=mask(image,0)
            rendered=mask(video['path'],at)
            iou=len(rendered & preview)/len(rendered | preview)
            assert min(len(preview),len(rendered))>150 and iou>.91,(at,iou)
            agreement.append(round(iou,4))
        emit(case='bilingual',portrait=True,shortLines=2,longLines=lines,margin=notice,missingGlyphDetected=True,
             timingPreserved=True,reopened=True,srt=True,proofreadHeights=heights,previewExportGlyphIoU=agreement)


def styles(d):
    with Service(d) as s:
        raw,=load(s,[fixture(d,duration=3)])
        target=film('竖屏目标',360,640)
        final=item(target,track=2,start=0,textRole='subtitle',text='保留正文',x=18,y=23)
        video=item(target,raw,length=1000)
        target=s('studio.create',dict(film=target))
        f=film('横屏样式')
        source=item(f,track=2,textRole='subtitle',text='蓝色',x=5,y=28)
        source['style'].update(color='#55ccff',font='serif',size=6)
        peer=item(f,track=2,textRole='subtitle',text='保留内容',start=1000,x=13,y=24)
        legacy=item(f,track=2,text='未标明用途',start=2000,x=10)
        v=item(f,raw,length=1000)
        v['grade'].update(light=10,saturation=130)
        f=s('studio.create',dict(film=f))
    with UI(d,d/'workspace') as w:
        open_edit(w)
        def preset(name):
            w.button('存预设')
            w.select('.desktop>.shade input',name)
            w.button('保存','.desktop>.shade')
            w.wait('query("[aria-label=属性来源]")?.value===arguments[0]','preset:'+name)
        focus(w,source)
        preset('蓝色字幕')
        w.button('复制属性')
        focus(w,peer)
        w.label('属性来源','copy')
        w.wait('query("[aria-label=属性来源]")?.value==="copy"&&query("[aria-label=字体与对齐]")?.checked')
        font='.style-scope [aria-label="字体与对齐"]'
        position='.style-scope [aria-label="包含位置"]'
        flags="Array.from(document.querySelectorAll('.style-scope input[type=checkbox]'),el=>+el.checked).join('')"
        w.interleave_checks(font,position)
        w.wait(flags+"==='011'",timeout=3)
        w.interleave_checks(position,font)
        w.wait(flags+"==='110'",timeout=3)
        toggle_style(w,font,False)
        space_on(w,font,"query(arguments[0]).checked")
        space_on(w,font,"!query(arguments[0]).checked")
        w.click('.apply-attributes')
        stored=saved(w,f['id'])
        after=stored['items'][1]
        assert after['text']==peer['text'] and after['x']==13 and after['y']==24
        assert after['style']['color']=='#55ccff' and after['style']['font']==peer['style']['font'],(after['style'],peer['style'])
        assert stored['items'][2]==f['items'][2]
        key(w,'Control_L','z')
        assert saved(w,f['id'])['items']==f['items']
        focus(w,source)
        w.label('应用范围','track')
        space_on(w,'.style-scope summary',"query(arguments[0]).parentElement.open")
        assert '未标明用途' in w.js('return query(".attr-legacy").innerText')
        w.has('应用到 1 个字幕片段')
        toggle_style(w,'.style-scope details input',True)
        w.has('已包含 1 条未标用途的旧文字')
        w.button('应用到 2 个字幕片段','.style-scope')
        applied=saved(w,f['id'])['items']
        assert applied[1]['style']['color']=='#55ccff' and applied[1]['text']==peer['text']
        legacy_out=applied[2]
        assert legacy_out['style']['color']=='#55ccff' and legacy_out['text']==legacy['text'] and legacy_out['x']==10
        key(w,'Control_L','z')
        assert saved(w,f['id'])['items']==f['items']
        focus(w,v)
        w.button('调色','.prop-tabs')
        preset('增加饱和度')
        w.button('工程','.cut-header')
        w.click('.fm-thumb[title="竖屏目标"]')
        w.button('打开工程')
        w.see('[data-clip="'+final['id']+'"]')
        focus(w,final)
        w.label('属性来源','preset:蓝色字幕')
        w.has('画幅已变')
        w.see('.attr-sample')
        w.shot('preset-review')
        w.click('.apply-attributes')
        text=saved(w,target['id'])['items'][0]
        assert text['style']==f['items'][0]['style'] and text['x']==18 and text['text']=='保留正文'
        focus(w,video)
        w.button('调色','.prop-tabs')
        w.label('属性来源','preset:增加饱和度')
        w.click('.apply-attributes')
        result=saved(w,target['id'])['items'][1]
        assert result=={**target['items'][1],'grade':f['items'][-1]['grade']}
        key(w,'Control_L','z')
        assert saved(w,target['id'])['items'][1]==target['items'][1]
        emit(case='styles',copyPaint=True,legacyConfirmation=True,keyboardScope=True,interleavedChecks=True,changedCanvas=True,subtitlePreset=True,gradeOnly=True,undo=True)
        w.done()


if __name__=='__main__':
    for scenario in [bilingual,styles]:
        with tempfile.TemporaryDirectory(prefix='tang-text-') as td:
            scenario(Path(td))
