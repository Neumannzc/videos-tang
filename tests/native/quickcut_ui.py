"""Choose a keyframe explicitly, then confirm the real copy and fallback reports."""
from pathlib import Path
import tempfile
from ui import UI, until
from quickcut import plate,load,Service,emit,codes

def run(d):
    with Service(d) as s:load(s,[plate(s)])
    with UI(d,s.root) as w:
        w.ready()
        w.size(1330,940)
        w.dock('editor')
        w.wait('query(".cutter video")?.readyState>=2')
        def set_time(name,sec):
            w.label(name,str(sec))
            w.js('document.activeElement.blur()')
        set_time('出点',6)
        set_time('入点',2.2)
        w.click('[aria-label=优先无损快剪]')
        w.has('入点未对齐关键帧')
        assert w.value('入点')=='00:00:02.200'
        w.button('改用前一入点 00:00:02.000','.quick-check')
        w.has('可尝试直接复制 100 帧')
        w.shot('quick-cut')
        w.click('.save-panel .primary')
        w.has('无损快剪 · 100 帧')
        first=until(lambda:next((a for a in w.api('snapshot')['lib']['assets'] if a['kind']=='clip'),None))
        assert first['clip']['quickCut']['copied']
        assert codes(s.root/first['file'])==list(range(50,150))
        set_time('出点',5.6)
        w.has('出点未对齐')
        w.click('.save-panel .primary')
        w.has('已精确编码 · 出点未对齐')
        w.dock('batch')
        w.wait('!!query(".batch-main")')
        w.wait('[...document.querySelectorAll(".batch-main .tick")].some(el=>el.innerText.includes("优先无损快剪"))')
        w.done()
        emit(case='quickcut-ui',userAlignment=True,range=[2000,6000],first=50,last=149,report=True,fallback=True,batch=True)

if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='tang-keyframe-') as d:run(Path(d))
