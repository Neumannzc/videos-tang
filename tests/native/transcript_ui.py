"""Operate text edits from import through actual saved undo and redo."""
from pathlib import Path
import tempfile
from ui import UI
from transcript import speech, load, Service, emit


def run(d):
    with Service(d) as s:
        path,cues=speech(s)
        load(s,[path])
    sub=d/'speaker.srt'
    sub.write_text('\n'.join(f'{n+1}\n00:00:0{2*n},400 --> 00:00:0{2*n+1},400\n{c["text"]}\n' for n,c in enumerate(cues)))
    with UI(d,s.root) as w:
        w.ready()
        w.size(1380,950)
        w.dock('analyze')
        sc='.analyze-frame'
        btn=lambda label:w.button(label,sc)
        btn('字幕')
        btn('导入字幕')
        w.x.path('导入字幕',sub)
        w.has('3 条字幕')
        # Auto-pause at the end of one sentence, then allow ordinary playback.
        w.click('.speech-time')
        w.wait('!query(".analysis-screen video").paused')
        w.wait('query(".analysis-screen video").paused')
        stop=w.js('return query(".analysis-screen video").currentTime')
        assert 1.4<=stop<2.1,stop
        w.async_js('await query(".analysis-screen video").play()')
        w.wait('query(".analysis-screen video").currentTime>arguments[0]+.7',stop,timeout=6)
        w.js('query(".analysis-screen video").pause()')
        emit(case='sentence-resume',stoppedAt=stop,resumed=True)
        w.click('.speech-lines .speech-text',2)
        w.select('.shade [role=dialog] input','深秋 海边')
        w.button('应用','.shade')
        w.has('深秋 海边')
        w.label('搜索转录稿','海边')
        btn('只留命中句 · 2')
        w.has('保留 2 / 3 句')
        w.button('上移一句',sc,1)
        w.wait('query(".speech-lines [data-sentence]").dataset.sentence==="2"')
        btn('撤销选段')
        w.wait('query(".speech-lines [data-sentence]").dataset.sentence==="0"')
        btn('重做选段')
        w.wait('query(".speech-lines [data-sentence]").dataset.sentence==="2"')
        w.click('.speech-numbers input[type=checkbox]')
        w.has('缩短 00:03.400')
        w.click('.speech-pauses summary')
        btn('检测静音')
        w.see('.speech-scroll input')
        w.click('.speech-scroll input')
        w.wait('query(".speech-scroll input").checked')
        w.click('.speech-scroll input')
        w.shot('transcript-pauses')
        w.click('.speech-pauses summary')
        w.size(995,730)
        assert w.js('return query(".analyze-content>.scroll").scrollWidth<=query(".analyze-content>.scroll").clientWidth+1')
        w.label('选择试听切点',1)
        w.shot('transcript-small')
        btn('试听切点')
        w.has('返回原片')
        w.wait('query(".analysis-screen video")?.currentTime>0.10',timeout=12)
        w.size(1380,950)
        btn('创建粗剪工程')
        w.wait('query(".film-name")?.innerText.includes("文字粗剪")')
        w.has('已保存 · v2')
        k=dict(id=next(i['id'] for i in w.api('studio.list') if '文字粗剪' in i['name']))
        def inspect():
            pieces=w.api('studio.open',k)['items']
            return [i['offset'] for i in pieces if i['kind']=='video'],[i['text'] for i in pieces if i['kind']=='text']
        assert inspect()==([4280,280],['深秋 海边','春天 海边']),inspect()
        w.shot('transcript-film')
        w.button('撤销 Ctrl+Z','.studio-frame')
        w.has('已保存 · v3')
        assert inspect()==([0],['春天 海边','雨后的青山','深秋 海边']),inspect()
        w.button('重做 Ctrl+Shift+Z','.studio-frame')
        w.has('已保存 · v4')
        assert inspect()==([4280,280],['深秋 海边','春天 海边']),inspect()
        w.done()
        emit(case='speech-ui',imported=3,final=2,audition=True,undo=True,redo=True,compact=995)


if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='tang-speech-') as d:run(Path(d))
