"""Exercise review decisions, history, QC and old/current media in private WebKit."""
from ui import UI, OUT
from review import Service, make, inputs, replacement, emit
from review_quality import arrange
from pathlib import Path
import tempfile


def run(d):
    with Service(d) as s:
        qa=arrange(s)
        key=next(i['id'] for i in qa['preview']['quality']['issues'] if i['code']=='black')
        s('edit_video',dict(id=qa['id'],revision=qa['revision'],action='expect',issue=key))
    with Service(d,init=False) as s:
        assert s('production_status',dict(id=qa['id']))['expectedIssues']==[key]
        ids=inputs(s,['雪山清晨','清晨树林','清晨海边','清晨小镇'],start=2)
        p=make(s,ids,count=2,queries=['清晨'],seconds=3,name='清晨短片',preference='quality')
        d1=p['decisions'][0]
        assert d1['chosen']['exact']=='asset' and '清晨' in d1['chosen']['evidence']
        a=dict(id=p['id'],revision=p['revision'])
        s('edit_video',dict(**a,clip=d1['clip'],action='feedback',vote='reject'))
        assert '待替换' in s('control_video',dict(**a,action='approve'),fail=True)
        q=replacement(s,p)
        assert not q['decisions'][0].get('feedback')
        b=dict(a,revision=q['revision'])
        diff=s('review.compare',b)
        assert len(diff['changes'])==1 and diff['id']==p['preview']['id']
        assert diff['changes'][0]['before']['asset']==d1['chosen']['asset']
        assert diff['changes'][0]['after']['asset']==q['decisions'][0]['chosen']['asset']
        s('review.compare',dict(b,compare=99),fail=True)
        s('review.compare',a,fail=True)
        emit(case='revision',approvalBlocked=True,feedbackReset=True,changes=1,restarted=True)
    with UI(d,s.root) as w:
        w.ready()
        w.size(1420,960)
        w.dock('produce')
        w.click('[data-production="'+p['id']+'"]')
        w.see('.pd-versions[open]')
        w.has('素材信息 · 名称')
        w.click('.pd-versions .pd-check-item button')
        w.wait('query(".pd-player video")?.dataset.source===arguments[0]',p['preview']['id'])
        w.wait('query(".pd-player video")?.currentTime>0.05',timeout=10)
        assert w.js('return btn("确认并导出").disabled')
        w.click('.pd-versions .pd-check-item button',1)
        w.wait('query(".pd-player video")?.dataset.source===arguments[0]',q['preview']['id'])
        w.button('接受','.pd-shot')
        w.has('已接受')
        w.button('待替换','.pd-shot',1)
        w.has('撤销待替换')
        assert w.js('return btn("确认并导出").disabled')
        w.button('撤销待替换','.pd-shot')
        w.wait('!btn("确认并导出").disabled')
        w.button('回看切点','.pd-shot',1)
        w.wait('query(".pd-player video")?.currentTime>0.55')
        w.shot('review-compare')
        w.click('[data-production="'+qa['id']+'"]')
        w.see('.pd-checks')
        if not w.js('return query(".pd-checks").open'):w.click('.pd-checks summary')
        w.button('撤销预期','[data-issue=black]')
        w.wait('!!btn("标为预期","[data-issue=black]")')
        w.button('标为预期','[data-issue=black]')
        w.wait('!!btn("撤销预期","[data-issue=black]")')
        w.click('[data-issue=black] .link')
        w.wait('query(".pd-player video")?.currentTime>0.1')
        w.shot('review-quality')
        w.size(995,730)
        assert w.js('return query(".pd-inspect").scrollWidth<=query(".pd-inspect").clientWidth+1')
        assert not w.js('return testErrors')
        w.done()
        emit(case='ui',compare=True,votes=True,quality=True,compactWidth=995)


if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='tang-review-') as d:run(Path(d))
