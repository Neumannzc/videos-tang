"""Run from the project root. Offline diagnostics, using disposable workspaces only."""
from pathlib import Path
from copy import deepcopy
import json
from itertools import permutations

from patterns import Service, load, fixture, uid, sha, emit, ff, item

def inputs(s, names, start=0):
    files = []
    for n, name in enumerate(names,start):
        f = fixture(s.folder, n, 640, 360, duration=2.4)
        files.append(f.rename(s.folder / (name + '.mp4')))
    return [a["id"] for a in load(s, files)]

def make(s, ids, count=1, **opts):
    args = dict(ids=ids, count=count, seconds=count, device="cpu",
                ratio="16:9", resolution=540, vision=False, delivery="review")
    args.update(opts)
    reply = s.raw(dict(id=12, method="create_video", params=args, wait=True))
    assert "result" in reply and (reply["ok"] or reply["result"]["state"] == "failed"), reply
    return reply["result"]

def refresh(s, p, film):
    saved = s("studio.save", dict(film=film, checkpoint=True))
    return s("control_video", dict(id=p["id"], revision=saved["revision"], action="refresh"), True)

def summary(p):
    return dict(state=p["state"], error=p.get("error"), gaps=p["gaps"],
                chosen=[d["chosen"]["title"] for d in p["decisions"]])


def opening(s):
    ids=inputs(s,['指定开头A','遮挡B'])
    for case in ['blocked','reuse','partial','fade','title']:
        p=make(s,ids,count=2,firstAsset=ids[0],mustUseAll=True)
        f=s('studio.open',dict(id=p['film']))
        a,b=f['items']
        assert a['asset']==ids[0] and a['length']==1000
        if case in ('blocked','reuse','partial'):
            upper=dict(deepcopy(b),track=f['tracks'][1]['id'],id=uid(),start=0,length=800,fit='stretch',silent=True,
                       opacity=50 if case=='partial' else 100)
            f['items'].insert(0,upper)
        elif case=='fade':
            a.update(intro='fade',introMs=600)
        else:
            a['start']+=500
            b['start']+=500
            item(f,start=0,length=500,track=2,text='片头',textRole='title')
        revised=refresh(s,p,f)
        check=revised['preview']['visibility']
        t=check['firstByAsset'][ids[0]]
        args=dict(id=p['id'],revision=revised['revision'],action='approve')
        if case in ('blocked','reuse'):
            assert check['firstPictureFrame']==0 and t==24 and check['issues'][0]['code']=='lateOpening',check
            if case=='reuse':assert revised['preview']['stats']['hits']>=1
            raw=s.raw(dict(id=17,method='control_video',params=args,wait=True))
            assert not raw['ok'] and '第 24 帧' in raw['error'],raw.get('error')
            assert not list((s.root/'exports').glob('*.mp4'))
        else:
            assert not check['issues'] and t==check['firstPictureFrame']
            if case=='partial':assert t==0
            if case=='fade':assert t>0
            if case=='title':assert t==15
            done=s('control_video',args,True)
            m=json.loads(Path(done['manifestPath']).read_text())
            assert m['sha256']==sha(done['outputPath'])
            assert m['verification']['firstByAsset'][ids[0]]==t
        emit(case=case,firstRequired=t,firstPicture=check['firstPictureFrame'],issues=len(check['issues']))


def assignment(s):
    ids=inputs(s,['雪山清晨A','雪山河流B','雪山河流C','清晨D','清晨E','清晨F'])
    words=['雪山','清晨','河流']
    results=[]
    for order in permutations(ids[:3]):
        result=make(s,ids,count=3,queries=words,requiredIds=order)
        assert result['state']=='review',summary(result)
        chosen=[d['chosen']['asset'] for d in result['decisions']]
        assert set(chosen)==set(ids[:3]) and chosen[1]==ids[0]
        results.append(chosen)
    assert all(row==results[0] for row in results)
    s('asset',dict(op='rename',id=ids[0],title='雪山湖泊A',category='地理'))
    impossible=make(s,ids,count=3,queries=words,requiredIds=ids[:3])
    assert impossible['state']=='failed' and '必用原片' in impossible['error']
    emit(case='assignment',permutations=len(results),uniqueSolutions=1,impossible=impossible['error'])


def conflict(s):
    ids=inputs(s,['海边','咖啡店'])
    term='雪山日出'
    missing=make(s,ids,queries=[term])
    pinned=make(s,ids,firstAsset=ids[0],queries=[term])
    assert missing['state']=='failed' and term in missing['gaps']
    assert pinned['state']=='review' and pinned['decisions'][0]['chosen']['asset']==ids[0]
    assert '首段关键词未命中' in pinned['decisions'][0]['reason'] and any(term in n for n in pinned['notes'])
    emit(case='conflict',notes=pinned['notes'])


def replacement(s,p,**extra):
    d=p['decisions'][0]
    return s('edit_video',dict(id=p['id'],revision=p['revision'],action='replace',
                      clip=d['clip'],shot=d['alternatives'][0]['id'],**extra),True)


def captions(s):
    ids=inputs(s,['蓝天','远山'])
    p=make(s,ids,title='只有片头文字',captions=False)
    q=replacement(s,p)
    assert not q['captionReview'] and not q['decisions'][0]['captionReview']
    def opened():return s('studio.open',dict(id=p['film']))
    f=opened()
    title=next(i for i in f['items'] if i['kind']=='text')
    assert title['textRole']=='title'
    f['items'].remove(title)
    r=refresh(s,q,f)
    assert not r['captionReview'] and not r['decisions'][0]['captionReview'] and not r['notes']
    f=opened()
    ordinary=item(f,track=2,text='普通贴纸',textRole='text',start=0,length=120)
    sub=item(f,track=2,text='第一句字幕',textRole='subtitle',start=120,length=650)
    q=refresh(s,r,f)
    assert q['captionReview']==[sub['id']] and len(q['captionChecks'])==1
    a=dict(id=p['id'],revision=q['revision'],clip=q['decisions'][0]['clip'],caption=sub['id'])
    s('edit_video',dict(a,action='check_caption',caption=ordinary['id']),fail=True)
    done=s('edit_video',dict(a,action='check_caption'),True)
    assert not done['captionReview'] and done['captionChecks'][0]['checked'] and done['preview']==q['preview']
    undone=s('edit_video',dict(a,action='uncheck_caption'),True)
    assert undone['captionReview']==[sub['id']]
    done=s('edit_video',dict(a,action='check_caption'),True)
    again=replacement(s,done)
    assert again['captionReview']==[sub['id']] and not again['captionChecks'][0]['checked']
    assert '版本' in s('edit_video',dict(a,action='check_caption'),fail=True)
    f=opened()
    sub=next(i for i in f['items'] if i['id']==sub['id'])
    sub['start']=1100
    moved=refresh(s,again,f)
    assert not moved['captionReview'] and not moved['captionChecks']
    f['revision']=moved['revision']
    sub.update(id=uid(),start=120,text='重新识别')
    fresh=refresh(s,moved,f)
    assert fresh['captionReview']==[sub['id']]
    f['revision']=fresh['revision']
    f['items'].remove(sub)
    last=refresh(s,fresh,f)
    assert last['changes'] and not last['captionReview'] and not last['decisions'][0]['captionReview']
    emit(case='captions',title=False,ordinary=False,replaced=True,checked=True,undo=True,
         staleBlocked=True,moved=0,transcribed=1,deleted=0,history=len(last['changes']))


def spans(s):
    ids=inputs(s,['变速'])
    p=make(s,ids)
    f=s('studio.open',dict(id=p['film']))
    clip=f['items'][0]
    cue=item(f,track=2,text='原片时间',textRole='subtitle',start=120,length=650)
    base=refresh(s,p,f)
    assert not base.get('captionReview')
    d=base['decisions'][0]
    s('edit_video',dict(id=base['id'],revision=base['revision'],clip=d['clip'],action='feedback',vote='keep'))
    f['revision']=base['revision']
    clip.update(speed=0.5,endSpeed=1.5)
    ramp=refresh(s,p,f)
    first=ramp['decisions'][0]
    assert first['sourceOut']==d['sourceOut'] and not first.get('feedback') and ramp['captionReview']==[cue['id']]
    f['revision']=ramp['revision']
    clip.update(offset=200,reverse=True,speed=1,endSpeed=2)
    revised=refresh(s,p,f)
    d=revised['decisions'][0]
    assert d['reverse'] and d['offset']==200 and d['sourceOut']==1700
    f['revision']=revised['revision']
    clip.update(reverse=False,freeze=True)
    d=refresh(s,p,f)['decisions'][0]
    assert d['freeze'] and d['sourceOut']==d['offset']==200
    emit(case='sourceSpan',sameSpanRampNeedsCaptionCheck=True,reverse=[200,1700],freeze=[200,200])


def reuse(s):
    a,b=inputs(s,['本次素材','已用素材'])
    old=make(s,[b],name='旧工程')
    p=make(s,[a],avoidUsed=True)
    q=s('control_video',dict(id=p['id'],action='supplement',revision=p['revision'],ids=[b]),True)
    d=q['decisions'][0]
    h=d['alternatives'][0]
    assert h['asset']==b and h['usedIn']==['旧工程']
    change=dict(id=p['id'],revision=q['revision'],action='replace',clip=d['clip'],shot=h['id'])
    assert '已在其他工程使用' in s('edit_video',change,fail=True)
    assert '已在其他工程使用' in s('edit_video',dict(change,reuseKey='wrong'),fail=True)
    new=replacement(s,q,reuseKey=h['reuseKey'])
    assert new['decisions'][0]['chosen']['asset']==b and new['decisions'][0]['reused']
    assert '确认复用' in new['changes'][-1] and old['state']=='review'
    emit(case='reuse',prior=h['usedIn'],rejected=2,confirmed=True)


if __name__=='__main__':
    for fn in (captions,spans,reuse,assignment,opening,conflict):
        with Service() as service:fn(service)
