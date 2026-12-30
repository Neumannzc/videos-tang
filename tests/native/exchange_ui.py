"""Desktop OTIO preflight, warnings and ownership of user-selected paths."""
from ui import UI
from exchange import Service, validate, project, emit
from pathlib import Path
import tempfile

def run(d):
    with Service(d) as s:
        f,_,_=project(s)
    with UI(d,s.root) as w:
        w.ready()
        w.size(1270,880)
        w.dock('studio')
        w.wait('query(".film-name")?.innerText.includes("剪辑交接")')
        w.button('导出','.studio-frame')
        w.button('交接 OTIO / Kdenlive','.output-panel')
        w.has('标题或普通文字')
        w.has('2 句字幕')
        w.shot('exchange')
        assert '重新选择' in w.deny('studio.exchange',dict(id=f['id'],op='export',revision=1,folder=str(d)))
        w.button('保存交接文件','.exchange-panel')
        w.has('交接文件已保存')
        path=next((s.root/'exports').glob('*.otiofiles'))
        validate(path)
        assert (path/'timeline.kdenlive').is_file()
        w.button('完成','.exchange-panel')
        w.gone('.exchange-panel')
        w.done()
        emit(case='exchange-ui',plan=True,scope=True,files=5)

if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='tang-handoff-') as d:run(Path(d))
