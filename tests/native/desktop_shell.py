"""Desktop object, Dock and window interactions on the private X display."""
import tempfile
import time
from pathlib import Path
from desktop import UI, emit, root, seed, until


def position(w,selector,xf=.5,yf=.5):
    return w.js("""const el=query(arguments[0]), r=el.getBoundingClientRect()
        const x=r.x+r.width*arguments[1],y=r.y+r.height*arguments[2]
        if(!el.contains(document.elementFromPoint(x,y)))throw Error('covered '+arguments[0]+' by '+document.elementFromPoint(x,y)?.outerHTML.slice(0,110))
        return [x,y]""",selector,xf,yf)


def point(w,selector,xf=.5,yf=.5):
    w.x.move(*position(w,selector,xf,yf))
    time.sleep(.12)


def click(w,selector,count=1,right=False,xf=.5,yf=.5):
    point(w,selector,xf,yf)
    for _ in range(count):
        for down in [1,0]:
            w.x.t.XTestFakeButtonEvent(w.x.d,3 if right else 1,down,5)
            w.x.sync()
        time.sleep(.05)
    time.sleep(.15)


def bounds(w,sel):
    return w.js("""const r=query(arguments[0]).getBoundingClientRect()
        return [r.left,r.top,r.width,r.height].map(Math.round)""",sel)


def saved(w,**expected):
    until(lambda:all(w.api('snapshot')['prefs'].get(k)==v for k,v in expected.items()),timeout=5)


def wallpaper(w):
    direct=w.js('return devicePixelRatio>1 || innerWidth>1920 || innerHeight>1200')
    if direct:
        w.wait('getComputedStyle(query(".wallpaper")).backgroundImage.includes("wallpaper.svg")')
    else:
        w.see('.wallpaper canvas')
        assert w.js("""const canvas=query('.wallpaper canvas')
          return canvas.width===1920 && canvas.height===1200 &&
            getComputedStyle(canvas.parentElement).backgroundImage==='none' &&
            getComputedStyle(canvas).objectFit==='cover'""")
    assert w.js('return getComputedStyle(query(".wallpaper")).pointerEvents==="none"')
    emit(case='wallpaper',cached=not direct)


def approach_divider(w):
    # Aiming at the line while a neighboring icon is enlarged must work
    # as well as aiming at its original position before entering the Dock.
    x,y=position(w,'.dock-divider')
    for neighbor in ('produce','settings'):
        point(w,'[data-app='+neighbor+']')
        time.sleep(.25)
        u,v=position(w,'.dock-divider')
        assert abs(u-x)<=1 and abs(v-y)<=1,(neighbor,x,y,u,v)
        w.x.move(u,v)
        time.sleep(.28)
        for coord in ((x,y),(u,v)):
            assert w.js('return document.elementFromPoint(...arguments)===query(".dock-divider")',*coord)


def objects(w):
    home='[data-shortcut=library]'
    w.select('.make-home textarea','临时制作草稿')
    click(w,home)
    w.see(home+'[aria-pressed=true]')
    assert not w.js('return !!query(".frame")')
    w.shot('desktop-selection')
    click(w,'.window-area',xf=.28,yf=.86)
    w.gone('[data-item=desktop][aria-pressed=true]')
    click(w,'[data-shortcut=clip]')
    w.x.key('Escape')
    w.gone('[data-item=desktop][aria-pressed=true]')
    click(w,'[data-shortcut=raw]',2)
    w.see('.library-frame .lib-link.raw.current')
    time.sleep(.3)
    click(w,'.open-asset')
    w.see('.open-asset[aria-pressed=true]')
    assert not w.js('return !!query(".details")')
    w.x.key('Right')
    w.wait('query(".open-asset",1).getAttribute("aria-pressed")==="true"')
    w.x.key('Return')
    w.see('.details')
    w.x.key('Escape')
    w.wait('query(".open-asset",1)?.getAttribute("aria-pressed")==="true"')
    w.click('[aria-label=视图] button:last-child')
    click(w,'.open-asset',2)
    w.see('.details')
    w.button('返回素材库')
    w.click('.asset-actions [title=收藏]')
    w.see('.asset-actions [title=取消收藏]')
    assert not w.js('return !!query(".details")')
    w.x.key('Control_L','w')
    w.gone('.library-frame')
    assert w.value('视频制作要求')=='临时制作草稿'
    click(w,home,2)
    w.see('.library-frame.focused')
    w.dismiss('library')
    click(w,'[data-shortcut=agent]')
    w.x.key('Control_L','o')
    w.see('.agent-frame.focused')
    w.dismiss('agent')
    emit(case='objects',selection=True,doubleClick=True,grid=True,list=True,keyboard=True,draft=True)


def switching(w):
    w.dock('library')
    w.dock('agent')
    w.dock('download')
    w.see('.download-frame.focused')
    w.x.key_event('Control_L',True)
    try:
        w.x.key('Tab')
        w.see('.window-switcher [aria-current=true] .mark.agent')
        w.shot('desktop-switcher')
        w.x.key('Escape')
        w.gone('.window-switcher')
    finally:
        w.x.key_event('Control_L',False)
        w.x.sync()
    w.see('.download-frame.focused')
    w.x.key('Control_L','Tab')
    w.see('.agent-frame.focused')
    w.x.key('Control_L','Shift_L','Tab')
    w.see('.library-frame.focused')
    w.dismiss('agent')
    w.dock('download')
    w.see('.download-frame.focused')
    time.sleep(.25)
    start=bounds(w,'.library-frame')
    w.drag('.library-frame .traffic',14,12,xf=.1)
    until(lambda:bounds(w,'.library-frame'),lambda rect:rect[0]==start[0]+14,timeout=3)
    w.see('.library-frame.focused')
    w.dismiss('library')
    w.dismiss('download')
    w.dock('projects')
    w.see('.fm-card')
    time.sleep(.3)
    click(w,'.fm-select',2)
    w.see('.fm-select[aria-pressed=false]')
    w.gone('.studio-frame')
    click(w,'.fm-card strong')
    w.gone('.studio-frame')
    click(w,'.fm-card strong',2)
    w.see('.studio-frame.focused')
    w.see('.save-stamp')
    w.dismiss('studio')
    w.dismiss('projects')
    emit(case='switching',cancel=True,forward=True,reverse=True,backgroundDrag=True,projectName=True)


def modal_keys(w):
    w.dock('library')
    w.open_asset()
    w.see('.detail-actions')
    w.js('btn("移入回收站").focus();btn("移入回收站").click()')
    dialog='.desktop>.shade [role=dialog]'
    w.see(dialog)
    for expected,keys in [('取消',()),('移入回收站',('Tab',)),('取消',('Tab',)),
                          ('移入回收站',('Shift_L','Tab')),('取消',('Tab',))]:
        if keys:w.x.key(*keys)
        w.wait('document.activeElement===btn(arguments[0],arguments[1])',expected,dialog,timeout=3)
    w.x.key('Return')
    w.gone(dialog)
    w.wait('document.activeElement===btn("移入回收站",".detail-actions")')
    w.dismiss('library')
    # A dialog in a background window must not disable the foreground editor.
    w.dock('projects')
    w.button('新建工程','.fm-header')
    w.see('.projects-frame .m-dialog')
    w.dock('studio')
    w.see('.studio-frame.focused .save-stamp')
    w.x.key('Control_L','t')
    w.see('.studio-frame .lane-clip.text')
    w.dismiss('studio')
    w.see('.projects-frame.focused .m-dialog')
    w.x.key('Escape')
    w.gone('.m-dialog')
    w.dismiss('projects')
    emit(case='modal-keys',cancelDefault=True,tabCycle=True,restoreFocus=True,studioShortcut=True)


def windows(w):
    w.dock('download')
    w.see('.download-frame')
    time.sleep(.3)
    frame='.download-frame'
    initial=bounds(w,frame)
    w.drag(frame+' .resize-edge.nw',-28,-20)
    after=until(lambda:bounds(w,frame),lambda rect:rect[0]==initial[0]-28,timeout=3)
    assert after==[initial[0]-28,initial[1]-20,initial[2]+28,initial[3]+20],(initial,after)
    w.drag(frame+' .traffic',30,20)
    moved=until(lambda:bounds(w,frame),lambda rect:rect[0]==after[0]+30,timeout=3)
    assert moved==[after[0]+30,after[1]+20,*after[2:]],moved
    click(w,frame+' .traffic',2,xf=.72)
    w.see(frame+'.maximized')
    w.button('还原窗口',frame)
    until(lambda:bounds(w,frame),lambda rect:rect==moved,timeout=4)
    click(w,'.window-area',xf=.06,yf=.84)
    w.gone(frame)
    click(w,'.window-area',xf=.06,yf=.84)
    w.see(frame+'.focused')
    w.dock('library')
    w.dock('library')
    w.see('.library-frame.focused')
    w.x.key('Control_L','m')
    w.gone('.library-frame')
    w.see('[data-app=library] .running-dot')
    w.dock('projects')
    w.see('.projects-frame.focused')
    w.click('.desktop-link')
    w.gone('.frame')
    w.click('.desktop-link')
    w.see('.projects-frame.focused')
    w.see('.download-frame')
    w.gone('.library-frame')
    w.button('窗口','.topbar')
    w.x.key('End')
    w.wait('document.activeElement===query(".window-menu button:last-child")')
    w.x.key('Escape')
    w.gone('.window-menu')
    w.wait('document.activeElement?.innerText==="窗口"')
    w.button('窗口','.topbar')
    w.click('.window-menu button:last-child')
    w.gone('.window-menu')
    w.dock('library')
    w.see('.library-frame.focused')
    for name in ['library','projects','download']:
        w.dismiss(name)
    emit(case='windows',resize=True,drag=True,restore=True,frontmost=True)


def dock(w):
    before=bounds(w,'.window-area')
    approach_divider(w)
    w.drag('.dock-divider',0,-12)
    saved(w,dockSize=62)
    w.x.move(480,440)
    assert bounds(w,'.window-area')[3]==before[3]-12
    click(w,'.dock-divider',2)
    saved(w,dockSize=50)
    w.drag('.dock-divider',0,-12)
    saved(w,dockSize=62)
    w.drag('[data-app=agent]',140,0)
    w.wait('query(".dock button",2).dataset.app==="agent"',timeout=4)
    assert not w.js('return !!query(".frame")')
    click(w,'[data-app=settings]',right=True)
    w.see('.desktop-pop')
    w.layout('.desktop-pop')
    w.shot('dock-menu')
    w.button('桌面与程序坞设置…','.desktop-pop')
    w.see('.settings-page .desk-range')
    w.x.move(450,350)
    time.sleep(.35)
    w.label('图标大小',42)
    w.label('悬停放大',150)
    w.label('双击窗口标题栏','minimize')
    saved(w,dockSize=42,dockMagnification=150,titleBarAction='minimize')
    w.shot('dock-options')
    click(w,'.settings-frame .traffic',2,xf=.7)
    w.gone('.settings-frame')
    point(w,'[data-app=studio]')
    time.sleep(.25)
    assert bounds(w,'[data-app=studio] .mark')[2]==63
    w.shot('dock-lens')
    click(w,'[data-app=settings]')
    w.see('.settings-frame.focused')
    time.sleep(.25)
    switch='.desk-option [role=switch]'
    w.click(switch,0)
    w.x.move(510,350)
    saved(w,dockAutoHide=True)
    w.wait('query(".dock").getBoundingClientRect().top>=innerHeight')
    assert bounds(w,'.window-area')[3]==before[3]+82
    for edge,x,y in [('底部',700,919),('左侧',0,460),('右侧',1419,460)]:
        w.button(edge,'.settings-page')
        w.x.move(650,300)
        w.wait('!!query(".dock-area.concealed")')
        time.sleep(.35)
        a,b,c,h=bounds(w,'.dock')
        assert a+c<=0 or b>=920 or a>=1420,(edge,a,b,c,h)
        w.x.move(x,y)
        w.wait('!query(".dock-area.concealed")',timeout=4)
        time.sleep(.3)
        w.layout('.dock')
        approach_divider(w)
        if x==0:
            w.drag('.dock-divider',8,0)
            saved(w,dockSize=50)
            w.drag('.dock-divider',-8,0)
            saved(w,dockSize=42)
        # Widening an adjacent icon must not move this button off the cursor.
        xf,yf=(.88,.5) if edge=='底部' else (.5,.88)
        px,py=position(w,'[data-app=download]',xf,yf)
        w.x.move(px,py)
        time.sleep(.35)
        assert w.js('return document.elementFromPoint(...arguments)?.closest("button")?.dataset.app==="download"',int(px),int(py))
        assert not w.js('return !!query(".dock-area.concealed")')
        w.shot('dock-'+str(x))
        w.x.move(650,300)
        w.wait('!!query(".dock-area.concealed")',timeout=4)
    saved(w,dockPosition='right')
    w.x.key('Control_L','Alt_L','d')
    saved(w,dockAutoHide=False)
    w.click(switch,1)
    w.gone('.running-dot')
    # Force a sibling update between activation and event handling. This
    # used to reset the second switch and lose its preference entirely.
    w.js("""const shortcuts=query(arguments[0],2),composer=query(arguments[0],3)
        window.addEventListener('click',()=>shortcuts.click(),{capture:true,once:true})
        composer.click()""",switch)
    saved(w,shortcuts=False,desktopComposer=False)
    w.click(switch,2)
    w.click(switch,3)
    saved(w,shortcuts=True,desktopComposer=True)
    for i in (2,3,4):w.click(switch,i)
    saved(w,dockIndicators=False,shortcuts=False,desktopComposer=False,wallpaperClick=False)
    click(w,'.window-area',xf=.08,yf=.85)
    w.see('.settings-frame.focused')
    w.dismiss('settings')
    w.gone('.make-home')
    w.gone('.desktop-apps')
    w.see('.folders')
    w.size(720,480)
    w.layout('.dock,.folders')
    w.dock('settings')
    w.layout('.settings-page,.settings-layout,.dock')
    w.api('prefs',dict(dockAutoHide=True,theme='dark'))
    w.deny('prefs',dict(dockPosition='top'))
    w.deny('prefs',dict(dockSize=-1))
    w.deny('prefs',dict(dockMagnification=1.2))
    w.deny('prefs',dict(dockOrder=['invalid/app']))
    emit(case='dock',resize=True,sort=True,settings=True,autoHide=3,indicators=True,shortcuts=True,
         dividerBothSides=True,stableIconTargets=True,interleavedSwitches=True)


def reopen(d):
    with UI(d,root(d)) as w:
        prefs=w.ready()['prefs']
        for k,v in dict(dockAutoHide=True,dockPosition='right',dockSize=42,dockMagnification=150,
                        dockIndicators=False,desktopComposer=False,shortcuts=False,wallpaperClick=False,titleBarAction='minimize').items():
            assert prefs[k]==v,prefs
        assert prefs['dockOrder'][2]=='agent'
        w.size(720,480)
        w.x.focus()
        w.see('.dock-area.concealed')
        w.gone('.make-home')
        click(w,'.window-area',right=True)
        w.button('桌面与程序坞设置…','.desktop-pop')
        w.button('恢复程序坞默认设置')
        saved(w,dockAutoHide=False,dockPosition='bottom',dockSize=50,dockMagnification=130,dockIndicators=True)
        w.api('prefs',dict(shortcuts=True,desktopComposer=True,dockAutoHide=True,dockPosition='left'))
        w.dismiss('settings')
        w.x.move(340,200)
        w.wait('query(".dock").getBoundingClientRect().right<=0')
        w.x.move(0,260)
        w.wait('query(".dock").getBoundingClientRect().left>=5')
        click(w,'[data-app=library]')
        w.see('.library-frame.focused')
        click(w,'[data-app=library]',right=True)
        w.layout('.desktop-pop')
        w.button('最小化窗口','.desktop-pop')
        w.gone('.library-frame')
        w.x.move(430,270)
        w.wait('query(".dock").getBoundingClientRect().right<=0')
        w.js("query('[data-app=editor]').focus()")
        w.x.key('Tab')
        w.wait('query(".dock").getBoundingClientRect().left>=5')
        position(w,'[data-shortcut=library]')
        w.shot('dock-keyboard')
        w.x.key('Return')
        w.see('.studio-frame.focused')
        w.dismiss('studio')
        w.api('prefs',dict(dockAutoHide=False,dockSize=76))
        for edge in ('left','right','bottom'):
            w.api('prefs',dict(dockPosition=edge))
            time.sleep(.4)
            w.layout('.dock,.desktop-apps,.folders,.make-card,.make-composer,.topbar')
            w.shot('small-'+edge)
        w.done()
        emit(case='reopen',persisted=True,reset=True,smallScreen=True,keyboardReveal=True)


if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='tang-shell-',dir='/tmp') as td:
        folder=Path(td)
        seed(folder,3,project=True)
        with UI(folder,root(folder)) as driver:
            driver.ready()
            driver.size(1420,920)
            wallpaper(driver)
            driver.x.focus()
            objects(driver)
            switching(driver)
            modal_keys(driver)
            windows(driver)
            dock(driver)
            driver.done()
        reopen(folder)
