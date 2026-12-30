"""Interactive trial exercised with actual clicks on a disposable virtual display."""
import os
from pathlib import Path
import tempfile

from agent_demo import QUESTIONS, prepared, examples
from harness import BIN, ROOT, emit, sha, until
from local_model import ORDER, MODEL, SERVER, validate_delivery
from ui import UI, OUT


def talk(w,text):
    previous=len(w.api('snapshot')['chat']['messages'])
    w.select('.agent-frame textarea',text)
    w.button('发送','.agent-frame')
    def answered(chat):
        return len(chat['messages'])>previous and (chat.get('approval') or not chat['busy'])
    chat=until(lambda:w.api('snapshot')['chat'],answered,timeout=240,delay=.2)
    rows=chat['messages'][previous:]
    assert rows[0]['role']=='user' and rows[0]['text']==text
    return chat,dict(roles=[r['role'] for r in rows],prompt=text,
                     approval=(chat.get('approval') or {}).get('action'))


def exercise():
    assert os.environ.get('TANG_PRIVATE_XVFB')=='1' and os.environ.get('TANG_TEST_PULSE')=='1'
    clips=examples()
    known=list(map(sha,clips))
    shots=['local-dialog-make','local-dialog-review','local-dialog-export']
    with tempfile.TemporaryDirectory(prefix='tang-gui-',dir='/tmp') as temp:
        home=Path(temp)
        workspace=home/'workspace'
        with prepared(home,workspace,BIN,clips) as (env,ids), UI(home,workspace,environment=env) as w:
            info=w.ready()
            assert len(info['lib']['assets'])==6
            w.size(1092,852)
            w.dock('agent')
            w.wait('query(".agent-frame .chat-provider")?.textContent==="本机离线对话"')
            assert w.value('当前项目')==info['lib']['projects'][0]['id']
            assert info['lib']['projects'][0]['name']=='午后'
            chat,one=talk(w,QUESTIONS[0])
            results=next(r['results'] for r in chat['messages'] if r.get('results'))
            assert set(v['local'] for v in results)==set(ids)
            assert not w.api('video.list_productions') and not chat.get('approval')
            chat,two=talk(w,QUESTIONS[1])
            grant=chat['approval']
            assert '不自动补充下载' in grant['links'] and '范围 · 仅本项目' in grant['links']
            assert two['approval']=='确认制作审片' and not w.api('video.list_productions')
            w.wait('!!btn("确认制作审片",".agent-frame")')
            pending='query(".agent-frame .tool-message:last-child .tool-title")?.textContent.trim()==="等待你确认"'
            w.wait(pending)
            w.gone('.agent-frame .tool-message:last-child .lucide-check-check')
            w.shot(shots[0])
            w.button('确认制作审片','.agent-frame')
            w.size(1420,920)
            w.button('查看制作与审片','.agent-frame',timeout=120)
            w.wait('!!btn("确认并导出") && !!query(".pd-review .pd-shot")',timeout=120)
            key=w.js('return query(".production-rows .current").dataset.production')
            def status():
                return w.api('video.production_status',dict(id=key))
            review=status()
            selected=[ids.index(d['chosen']['asset'])+1 for d in review['decisions']]
            assert selected==ORDER and review['state']=='review'
            assert review['duration']==3000 and review['revision']==1 and review['spec']['maxDownloads']==0
            w.wait('query(".pd-screen video")?.readyState>=2',timeout=30)
            w.shot(shots[1])
            w.dock('agent')
            until(lambda:not w.api('snapshot')['chat']['busy'],timeout=200,delay=.2)
            chat,three=talk(w,QUESTIONS[2])
            assert three['approval']=='导出成片'
            prior=status()
            assert not prior.get('approved') and not prior.get('output')
            assert not list((workspace/'exports').glob('*.mp4'))
            w.wait('!!btn("导出成片",".agent-frame")')
            w.wait(pending)
            w.gone('.agent-frame .tool-message:last-child .lucide-check-check')
            w.wait('query(".agent-frame .approve-download p")?.innerText.includes("当前状态 · 待审片 · ")')
            w.shot(shots[2])
            w.button('导出成片','.agent-frame')
            done=until(status,lambda item:item['state']=='done',timeout=120,delay=.25)
            assert done['approved']==1 and len(w.api('video.list_productions'))==1
            until(lambda:not w.api('snapshot')['chat']['busy'],timeout=200,delay=.25)
            commands=[m['tool'] for m in w.api('snapshot')['chat']['messages'] if m['role']=='tool']
            assert all(k in commands for k in ('library_search','create_video','control_video'))
            movie=Path(done['outputPath'])
            assert movie.parent==workspace/'exports'
            checked=validate_delivery(movie.parent,known,sha(movie))
            w.done()
        assert not list((home/'run').glob('tang-*/*.sock'))
        emit(desktop=sha(BIN/'tang-video'),engine=sha(BIN/'tangd'),cli=sha(BIN/'tang-video-cli'),
             server=sha(SERVER),model=sha(MODEL),inputs=known,selected=selected,history=[one,two,three],
             calls=commands,beforeMake=0,beforeExport=0,outputs=1,revision=1,automaticClicks=True,
             pendingCards=2,localizedReview=True,
             video=sha(movie),sources=checked['sheetHash'],clips=checked['verifiedClips'],
             scripts={k:sha(ROOT/k) for k in ('试用本机Agent.sh','tests/native/agent_demo.py',
                                               'tests/native/agent_demo_check.py')},
             screens={name:sha(OUT/(name+'.png')) for name in shots},stopped=True)


if __name__=='__main__':
    if not __debug__:raise SystemExit('需要开启断言')
    exercise()
