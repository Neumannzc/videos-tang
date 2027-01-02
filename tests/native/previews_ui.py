"""Drive the actual monitor, cache ruler, continuous preview and live invalidation."""
from ui import UI
from previews import arrange,Service,emit
from pathlib import Path
import tempfile

def run(d):
    with Service(d) as s:
        arrange(s)
    with UI(d,s.root) as w:
        w.ready()
        w.size(1270,880)
        # Click at the first opportunity, before a late mount effect could
        # overwrite the user's choice. Do not click again to mask a lost open.
        w.js("""
          const first=new MutationObserver(()=>{
            const button=query('.monitor .zone-tools button[title="后台预览"]')
            if(!button || button.disabled)return
            first.disconnect()
            button.click()
          })
          first.observe(document.body,{subtree:true,childList:true})
        """)
        w.dock('studio')
        w.wait('query(".film-name")?.innerText.includes("预览区间")')
        pop=lambda:w.button('后台预览','.monitor')
        action=lambda name:w.button(name,'.zone-pop')
        ready=lambda:w.wait('document.querySelectorAll(".rail-band.ready").length===3',timeout=60)
        action('准备全片')
        w.see('.rail-band.rendering')
        ready()
        w.shot('previews')
        action('分段回放')
        w.wait('query(".viewbox video")?.currentTime>0.1')
        first=w.js('return query(".viewbox video").src')
        w.wait('query(".viewbox video")?.currentTime>0.05 && query(".viewbox video").src!==arguments[0]',first,timeout=15)
        w.button('返回时间线','.monitor')
        w.gone('.viewbox video')
        w.js('query(".lane-clip.text").dispatchEvent(new MouseEvent("dblclick",{bubbles:true}))')
        w.label('字幕内容','树影斑驳')
        w.js('document.activeElement.blur()')
        w.wait('[...document.querySelectorAll(".rail-band")].map(v=>v.dataset.state).join(",")==="ready,dirty,ready"')
        pop()
        w.size(1010,730)
        w.layout('.monitor>.m-head,.zone-pop,.viewbox')
        w.shot('previews-dirty')
        action('更新预览')
        ready()
        w.label('预览清晰度','480')
        w.wait('document.querySelectorAll(".rail-band.dirty").length===3')
        w.see('.zone-pop input[type=checkbox]:checked')
        w.click('.zone-pop input[type=checkbox]')
        w.gone('.zone-pop input[type=checkbox]:checked')
        action('隐藏区间')
        w.gone('.rail-band')
        w.done()
        emit(case='previews-ui',firstOpen=True,count=3,continuous=True,dirty=[1],changedResolution=True,proxyToggle=True)

if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='tang-preview-ui-') as d:run(Path(d))
