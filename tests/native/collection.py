"""Source accounting and resumability, with the real isolated plugin runner."""
from sites import *
from uuid import uuid4
def run():
    with site() as (s,p):
        def create(state='review',**kwargs):
            spec=dict(count=2,seconds=3,vision=False,queries=['街景','日落'],resolution=540,device='cpu')
            spec.update(kwargs)
            return s.production(s('create_video',spec)['id'],state)
        def control(v,action,state='review',**opts):
            s('control_video',dict(action=action,id=v['id'],**opts))
            return s.production(v['id'],state)
        def asset(n,name):
            file=fixture(p.folder,n).rename(p.folder/(name+'.mp4'))
            return s('import_assets',dict(files=[file]),True)[0]['asset']
        street=asset(0,'街景')
        color=asset(1,'日落')
        other=asset(2,'大楼')
        single=dict(ids=[street],firstAsset=street)
        missing=create('failed',**single)
        assert not p.trace() and not p.trace('query') and missing['gaps']==['日落'] and not s('list_films'),missing.get('error')
        assert 980<=missing['shortfallMs']<=1000,missing['shortfallMs']
        short=control(missing,'supplement',ids=[color])
        assert short['revision']==1 and short['sources'][0]['analysis']['reused']
        limited=create('failed',count=1,queries=[],ids=[street],seconds=5)
        shorter=control(limited,'accept_short')
        assert shorter['duration']==2000 and shorter['spec']['allowShort']
        assert '必用' in s('create_video',dict(ids=[street],requiredIds=[other]),fail=True)
        assert '必用' in s('create_video',dict(ids=[street,other],count=1,mustUseAll=True),fail=True)
        reject=create('failed',ids=[street,other],mustUseAll=True,maxDownloads=1)
        assert not reject.get('film') and '必用' in reject['error'] and not p.trace('query')
        bad=p.add(3,'无效链接')
        p.cfg['failed']=[bad]
        p.save()
        required=create('failed',ids=[street,color],links=[bad],requiredLinks=[bad],maxDownloads=1)
        assert '必用' in required['error'] and p.trace()==[bad] and not p.trace('query')
        local=create(ids=[street,color],maxDownloads=2,mustUseAll=True)
        assert not p.trace('query') and local['spec']['requiredIds']==[street,color]
        emit(step='local',missing=missing['gaps'],shortfall=missing['shortfallMs'],supplement=True,shortVersion=shorter['duration'],requiredChecks=4,unsolicitedQueries=0)
        slow=p.add(4,'暂停下载')
        limit=p.add(5,'触发限流')
        skip=p.add(6,'不应触发')
        p.cfg.update(limited=[limit,'限流'],slow=[slow])
        p.save()
        blocked=create('failed',**single,links=[limit,skip],maxDownloads=2)
        assert p.trace()==[bad,limit] and '限流' in blocked['error'] and not p.trace('query')
        limited=create('failed',**single,queries=['街景','限流'],maxDownloads=1)
        assert p.trace('query')==['限流'] and '限流' in limited['error']
        k1=p.add(7,'不匹配的场景','广场')
        k2=p.add(8,'广场全景','广场',part=2)
        bounded=create('failed',**single,queries=['街景','广场'],maxDownloads=1)
        again=control(bounded,'retry','failed')
        assert p.trace()==[bad,limit,k1] and p.trace('query')==['限流','广场']
        assert again['id']==bounded['id'] and [i['link'] for i in again['sources'] if i['kind']=='fill']==[link(7)]
        emit(step='budget',spent=1,limit=1,queryRetries=0,blocked=blocked['limited'],reusedOnRetry=again['sources'][-1]['analysis']['reused'])
        project=s("project",dict(op='create',name="素材收集"))
        r=create('done',**single,queries=['街景','广场'],project=project,maxDownloads=2,links=[bad],delivery='export')
        assert not r.get('preview') and r['sources'][1]['download']['state']=='error'
        assert p.trace()[-2:]==[bad,k2] and r['sources'][-1]['link']==k2
        sheet=json.loads(Path(r['manifestPath']).read_text())
        row=sheet['clips'][1]['source']
        assert row['page']==2 and row['bvid']==k2.split(':')[0] and sha(r['outputPath'])==sheet['sha256']
        explicit=create(**single,queries=['街景','广场'],links=[k2],maxDownloads=1)
        assert explicit['sources'][1]['download']['state']=='existing'
        assert p.trace().count(k2)==1
        otherProject=s('project',dict(op='create',name='复用'))
        reuse=create(**single,project=otherProject,queries=['街景','广场'],maxDownloads=1)
        assert p.trace().count(k2)==1 and any(r.get('reusedLocal') for r in reuse['sources'])
        assert any(a['id']==row['asset'] for a in s('library_search',dict(project=otherProject)))
        emit(step='fill',part=2,identified=True,reused=True,project=True,rejectedIncoming=bad,artifacts=1)
        p.cfg['lists']['暂停下载']=[slow]
        p.save()
        spec=dict(**single,count=2,seconds=3,vision=False,queries=['街景','暂停下载'],maxDownloads=1,resolution=540)
        token=uuid4().hex
        vid=s('create_video',spec,operation=token)['id']
        assert s('create_video',spec,operation=token)['id']==vid
        s('create_video',dict(spec,count=3),operation=token,fail=True)
        until(lambda:slow in p.trace())
        paused=control(dict(id=vid),'pause','paused')
        assert paused['sources'][0]['analysis']['state']=='done'
        s('retry_task',dict(id=paused['sources'][1]['download']['job']),fail=True)
        p.cfg['slow']=[]
        p.save()
        s.kill();s.start()
        assert s('create_video',spec,operation=token)['id']==vid
        resumed=control(paused,'resume')
        assert resumed['sources'][0]['analysis']['attempts']==1 and resumed['sources'][0]['analysis']['reused']
        assert p.trace().count(slow)==2 and p.trace('query').count('暂停下载')==1
        s('control_video',dict(action='cancel',id=vid))
        s('control_video',dict(action='resume',id=vid),fail=True)
        emit(step='recovery',interruptedDownload=True,distinctWorks=1,resumed=True,attempts=2,cancelFinal=True)
if __name__=='__main__':run()
