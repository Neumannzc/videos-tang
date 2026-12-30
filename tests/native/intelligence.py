"""Shot batches, dependency-scoped caching and precise edit approvals."""
from patterns import *
from offline import speech
import sqlite3

def analyze(s,k,**spec):
    r=s('analyze_assets',dict(ids=[k],**spec),True)[0]
    assert r['state']=='done'
    return r

def batches():
    with Service() as s:
        enable_models(s)
        path=s.folder/'跨批分镜.mp4'
        ff('-f','lavfi','-i','color=c=red:s=224x224:r=30:d=0.5',
           '-f','lavfi','-i','color=c=blue:s=224x224:r=30:d=0.5',
           '-f','lavfi','-i','testsrc2=s=224x224:r=30:d=1,gblur=sigma=24',
           '-filter_complex','[0:v][1:v]concat=n=2:v=1:a=0,loop=loop=24:size=30:start=0,setpts=N/(30*TB)[cuts];[cuts][2:v]concat=n=2:v=1:a=0[all]',
           '-map','[all]','-c:v','libx264','-threads','2','-crf','14','-t','26',path)
        a,=load(s,[path])
        k=a['id']
        assert analyze(s,k,threshold=24,vision=True)['shots']==51
        shots=s('studio.insight',dict(id=k))['shots']
        assert shots[-1]['blur']
        assert [v['label'] for v in shots[:50]]==['纯红色','纯蓝色']*25
        hits=s('semantic_search',dict(query='',options=dict(clean=True,unique=True)))
        assert len(hits)==2 and sorted(x['start'] for x in hits)==[0,500],hits
        emit(shots=51,acrossBatches=True,filteredBlur=True,unique=2)

def revisions():
    with Service() as s:
        enable_models(s)
        a,=load(s,[speech(s.folder)])
        k=a['id']
        db=s.root/'.tang-workspace/index.sqlite'
        def flags(r):
            return (r['reused'],r['reusedPicture'],r['reusedVoice'])
        def change(component):
            with sqlite3.connect(db) as con:
                before=con.execute('select engine from shot_sets where asset=?',(k,)).fetchone()[0].split('/')
                before[component]='b'*64
                con.execute('update shot_sets set engine=? where asset=?',('/'.join(before),k))
        def vectors():
            with sqlite3.connect(db) as con:
                return con.execute("SELECT id,embedding FROM shots WHERE asset=? ORDER BY t0",(k,)).fetchall()
        assert flags(analyze(s,k,vision=True))==(False,False,False)
        vec=vectors()
        assert vec and all(len(r[1])==2048 for r in vec)
        assert flags(analyze(s,k,vision=True,voice=True))==(False,True,False)
        assert vectors()==vec
        before=s('studio.insight',dict(id=k))
        assert before['subtitles']
        assert flags(analyze(s,k,vision=True,voice=True))==(True,True,True)
        change(1)
        assert flags(analyze(s,k,vision=True,voice=True))==(False,True,False)
        assert vectors()==vec
        change(0)
        assert flags(analyze(s,k,vision=True,voice=True))==(False,False,True)
        assert before['subtitles']==s('studio.insight',dict(id=k))['subtitles']
        assert flags(analyze(s,k,threshold=45))==(False,False,True)
        assert flags(analyze(s,k,threshold=45,force=True))==(False,False,False)
        vec=vectors()
        assert vec and all(len(row[1])==2048 for row in vec)
        with sqlite3.connect(db) as con:
            con.execute("CREATE TRIGGER fail_vectors BEFORE INSERT ON shots BEGIN SELECT RAISE(ABORT,'mock interrupted insert'); END")
        s('analyze_assets',dict(ids=[k],force=True),True,fail=True)
        with sqlite3.connect(db) as con:
            con.execute('DROP TRIGGER fail_vectors')
        assert flags(analyze(s,k,threshold=45))==(True,True,True)
        assert vectors()==vec
        src=s.root/a['file']
        import shutil
        duplicate=src.parent/'独立来源同样内容.mp4'
        shutil.copyfile(src,duplicate)
        assert s('scan',{},True)['added']==1
        other=next(r for r in s('snapshot')['lib']['assets'] if r['id']!=k)
        assert other['sha']==a['sha']
        assert flags(analyze(s,other['id'],threshold=45,vision=True,voice=True))==(True,True,True)
        second=s('studio.insight',dict(id=other['id']))
        assert second['subtitles']==before['subtitles']
        assert {v['id'] for v in second['shots']}.isdisjoint({r[0] for r in vec})
        emit(duplicateReused=True,independentIds=True)
        stat=src.stat()
        with src.open('r+b') as f:
            f.seek(160);f.write(b'altered!')
        os.utime(src,ns=(stat.st_atime_ns,stat.st_mtime_ns))
        s('analyze_assets',dict(ids=[k],vision=True,threshold=45),True,fail=True)
        emit(voiceChangeReusesPicture=True,pictureChangeReusesVoice=True,thresholdChangeReusesVoice=True,
             failedReindexRolledBack=True,force=True,modifiedRejected=True)

def rough():
    from decisions import check_approval
    with Model() as m,Service() as s:
        path=s.folder/'剪辑.mp4'
        ff('-f','lavfi','-i','color=c=blue:s=320x180:r=24:d=1.5','-f','lavfi','-i','color=c=red:s=320x180:r=24:d=2.5',
           '-filter_complex','[0:v][1:v]concat=n=2:v=1:a=0[out]','-map','[out]','-c:v','libx264','-threads','2',path)
        asset,=load(s,[path])
        k=asset['id']
        assert analyze(s,k)['shots']==2
        choices=[dict(asset=k,start=1500,end=4000),dict(asset=k,start=0,end=1500)]
        options=dict(chosen=choices,seconds=2,count=2)
        draft=s('plan_video',dict(options,title='测试'))
        assert draft['actual']==2000
        assert [v['start'] for v in draft['shots']]==[1500,0]
        spans=[(v['usedStart'],v['usedEnd']) for v in draft['shots']]
        assert spans==[(2250,3250),(250,1250)]
        assert spans==[(v['offset'],v['offset']+v['length']) for v in draft['film']['items'] if v['kind']=='video']
        for case in [dict(options,count=1),dict(queries=['海面','日落'],count=1),dict(options,chosen=[dict(choices[0],end=2200)])]:
            s('plan_video',case,fail=True)
        s('models',m.profile())
        m.call('semantic_search',query='镜头')
        state=s.turn('在本地素材库里搜索镜头')
        rows=state['messages'][-2]['hits']
        assert len(rows)==2
        first=next(i+1 for i,row in enumerate(rows) if row['start']==0)
        m.call('create_rough_cut',numbers=[first],seconds=1,count=1)
        req=s.turn('用刚才第%d个镜头制作粗剪方案'%first)['approval']
        assert req['draft'] and '00:00:00.250 – 00:00:01.250' in req['links'][0],req
        check_approval(s,'',False)
        assert not s('list_films') and not list((s.root/'exports').rglob('*.mp4'))
        emit(used=spans,invalid=3,approval=req['links'],rejectionCreatesNothing=True)

if __name__=='__main__':
    rough()
    batches()
    revisions()
