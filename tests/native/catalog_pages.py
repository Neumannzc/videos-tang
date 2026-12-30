"""Regression for rich catalogs, restart, project paging and stale cursors."""
import os
import fcntl
import sqlite3
import tempfile
import time
from catalog_scale import TOTAL, PROJECT, seed, identity
from harness import Service, emit, encode, fixture, until
from webdriver import Browser


def visit(s, rich, appended):
    with sqlite3.connect(s.root/'.tang-workspace/index.sqlite') as db:
        size=db.execute("SELECT sum(length(cast(data AS blob))) FROM assets").fetchone()[0]
    assert not rich or size>64*1024**2
    ids=[identity(i) for i in range(TOTAL,0,-1)]
    project=ids[::2]
    if appended:
        ids.insert(0,appended)
        project.insert(0,appended)
    for summary in [False,True]:
        t=time.monotonic()
        page=s('snapshot',dict(summary=summary))['lib']
        first_ms=round((time.monotonic()-t)*1000,1)
        count=len(page['assets'])
        assert page['next'] and count<=(256 if summary else 1024)
        assert page['projects'][0]['count']==len(project) and not page['projects'][0]['assets']
        rows,links=[],[]
        pages=0
        largest=0
        while True:
            pages+=1
            largest=max(largest,len(encode(page).encode()))
            for a in page.get('assets',[]):
                rows.append(a['id'])
                if summary:assert 'comments' not in a and 'description' not in a
                elif a['id']!=appended:assert len(a.get('comments',[]))==(5 if rich else 0)
            links.extend([asset for p,asset in page.get('links',[]) if p==PROJECT])
            if not page.get('next'):break
            page=s('catalog.page',page['next'])
            assert not page.get('reset') and pages<1000
        assert rows==ids and sorted(links)==sorted(project)
        assert largest<5*1024**2
        emit(case='pages',rich=rich,summary=summary,rows=len(rows),bytes=size,pages=pages,
             maxPageBytes=largest,firstRows=count,firstMs=first_ms,project=len(links))
    detail=s('catalog.detail',dict(id=identity(2)))
    assert '画面介绍' in detail['description'] and len(detail.get('comments',[]))==(5 if rich else 0)


def desktop(d,root,rich,appended):
    t=time.monotonic()
    with Browser(d,root) as w:
        w.wait('document.querySelector("[data-app=library]:enabled")!=null')
        opened=time.monotonic()
        w.js('document.querySelector("[data-app=library]").click()')
        w.wait('document.querySelector(".project-item button")')
        w.js('document.querySelector(".project-item button").click()')
        w.wait('document.querySelector(".lib-total")?.innerText===arguments[0]',str(TOTAL//2+int(bool(appended)))+' 项')
        ready=time.monotonic()
        if appended:assert w.js('return document.querySelector(".asset-card").dataset.id')==appended
        w.js('[...document.querySelectorAll("button")].find(b=>b.innerText==="末页").click()')
        w.wait('document.querySelector(".asset-card:last-child")?.dataset.id===arguments[0]',identity(2))
        w.js('document.querySelector(".asset-card:last-child .open-asset").click()')
        w.wait('document.querySelector(".detail-info")?.innerText.includes("画面介绍")')
        w.js('document.querySelector(".detail-tabs button:nth-child(2)").click()')
        if rich:w.wait('document.querySelectorAll(".comment").length===5')
        else:w.wait('document.querySelector(".detail-info")?.innerText.includes("暂无评论")')
        w.js('document.querySelector(".detail-actions [title=收藏]").click()')
        w.wait('document.querySelector(".detail-actions [title=取消收藏]")')
        w.js('document.querySelector(".detail-actions [title=取消收藏]").click()')
        w.wait('document.querySelector(".detail-actions [title=收藏]")')
        if appended:
            w.js('document.querySelector("[data-app=produce]").click()')
            w.wait('document.querySelector(".production-rows button[data-production]")')
            for _ in range(5):
                w.js('[...document.querySelectorAll(".production-rail button")].find(b=>b.innerText==="下一页").click()')
            w.wait('document.querySelector(".production-rows button strong")?.innerText==="历史 3"')
            w.js('document.querySelector(".production-rail select").value=arguments[0];document.querySelector(".production-rail select").dispatchEvent(new Event("change",{bubbles:true}))',PROJECT)
            w.wait('document.querySelectorAll(".production-rows button[data-production]").length===3')
            w.wait('document.querySelector(".production-rows button strong")?.innerText==="历史 2"')
        w.quit_ui()
    def idle():
        with (root/'.tang-workspace/engine.lock').open('rb') as lock:
            try:fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
            except BlockingIOError:return False
            return True
    until(idle,timeout=25)
    emit(case='desktop',rich=rich,restarted=bool(appended),openMs=round((opened-t)*1000),
         projectMs=round((ready-t)*1000),last=identity(2),comments=5 if rich else 0,history=204 if appended else 0)


def run(rich):
    with tempfile.TemporaryDirectory(prefix='tang-pages-') as d:
        with Service(d) as s:
            seed(s,TOTAL)
            if rich:
                comments=[dict(name='测试者',text='测试'*80,date='2026-12-29',likes=n) for n in range(5)]
                with sqlite3.connect(s.root/'.tang-workspace/index.sqlite') as db:
                    db.execute("UPDATE assets SET data=json_set(data,'$.comments',json(?))",(encode(comments),))
            visit(s,rich,None)
        desktop(d,s.root,rich,None)
        with Service(d,init=False) as s:
            old=s('snapshot',dict(summary=True))['lib']
            assert old['totals']['all']==TOTAL
            t=time.monotonic()
            for _ in range(10):
                same=s('snapshot',dict(summary=True,token=old['token']))['lib']
                assert not same['delta']['changed'] and same['totals']==old['totals']
            warm=(time.monotonic()-t)*100
            s('project',dict(op='remove',id=PROJECT,asset=identity(2)))
            assert s('catalog.page',old['next'])=={'reset':True}
            fewer=s('snapshot',dict(summary=True,token=old['token']))['lib']
            assert fewer['projects'][0]['count']==TOTAL//2-1 and fewer['token']!=old['token']
            s('project',dict(op='add',id=PROJECT,asset=identity(2)))
            assert s('catalog.page',fewer['next'])=={'reset':True}
            old=s('snapshot',dict(summary=True))['lib']
            assert old['projects'][0]['count']==TOTAL//2
            emit(case='updates',rich=rich,warmAverageMs=round(warm,2),membershipInvalidatedTwice=True)
            new=s('import_assets',dict(project=PROJECT,files=[fixture(s.folder,3)]),True)[0]['asset']
            assert s('catalog.page',old['next'])=={'reset':True}
            updated=s('snapshot',dict(token=old['token'],summary=True))['lib']
            assert updated['totals']['all']==TOTAL+1
            diff=updated['delta']
            assert len(diff['changed'])==1 and diff['changed'][0]['index']==0 and diff['changed'][0]['asset']['id']==new
            with sqlite3.connect(s.root/'.tang-workspace/index.sqlite') as db:
                db.execute("UPDATE assets SET data=json_set(data,'$.note','已更新') WHERE rowid<=5100")
                for i in range(204):
                    data=dict(schema=1,id=identity(i+1),created=i,updated=i,name='历史 '+str(i),state='done',
                              target=1000,spec={'project':PROJECT} if i<3 else {})
                    db.execute("INSERT INTO productions VALUES(?,?,NULL,'done',?,?)",(data['id'],i,encode(data),encode(data)))
            reset=s('snapshot',dict(token=old['token'],summary=True))['lib']
            assert reset['next'] and not reset['delta']
            assert len(s('list_productions',dict(project=PROJECT)))==3
            assert len(s('list_productions',dict(offset=200)))==4
        with Service(d,init=False) as s:visit(s,rich,new)
        desktop(d,s.root,rich,new)


if __name__=='__main__':
    assert __debug__ and os.environ.get('TANG_PRIVATE_XVFB')=='1' and os.environ.get('DISPLAY','').startswith(':')
    for rich in [False,True]:run(rich)
