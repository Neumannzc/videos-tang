"""Editing, batch media, export ranges and audio-block contracts."""
from patterns import *
import base64
def sound(s,f,start,end,peak=0):
    r=s('studio.sound',dict(film=f,start=start,end=end,peak=peak))
    data=array('f',base64.b64decode(r['samples']))
    assert len(data)==(end-start)*96
    return data,r['peak']
def level(data,offset=0,n=960):
    return sum(map(abs,data[offset:offset+n]))
def out(s,f,start,end,codec='h264',fail=False,device='cpu',**settings):
    return s('export_film',dict(id=f['id'],revision=f['revision'],settings=dict(start=start,end=end,codec=codec,device=device,**settings)),True,fail=fail)
def save(s,f):
    f.update(s('studio.save',dict(film=f,checkpoint=True)))
def trash(s,a,revert=False):
    s('asset',dict(op='restore' if revert else 'trash',id=a['id']))
def complete(s,job):
    return until(lambda:s('task_status',dict(id=job['id']))[0],lambda j:j['state'] not in ('running','queued'))
def pixel(file,at,x=160,y=90):
    raw=ff('-ss',str(at),'-i',file,'-frames:v','1','-pix_fmt','rgb24','-f','rawvideo','-')
    k=(y*320+x)*3
    return list(raw[k:k+3])
def recent_projects():
    def check(s,projects):
        expected=[f['id'] for f in reversed(projects)]
        for grid in (False,True):
            assert [c['id'] for c in s('studio.list',dict(grid=grid))]==expected
    with Service() as s:
        projects=[s('studio.create',dict(film=film('排序 '+str(i)))) for i in range(16)]
        check(s,projects)
        projects.reverse()
        for f in projects:
            f['name']+=' 已改'
            f.update(s('studio.save',dict(film=f)))
        check(s,projects)
        s.kill()
        s.start()
        check(s,projects)
        emit(recentProjects=len(projects),gridAndFull=True,latestAfterReopen=True)
def run():
    recent_projects()
    with Service() as s:
        base=s.folder/'双声道.mp4'
        ff('-f','lavfi','-i','color=red:s=320x180:r=25:d=1','-f','lavfi','-i','color=blue:s=320x180:r=25:d=1',
           '-f','lavfi','-i','aevalsrc=0.15*sin(2*PI*300*t)|0.09*sin(2*PI*450*t):d=2:s=48000',
           '-filter_complex','[0:v][1:v]concat=n=2:v=1:a=0[out]','-map','[out]','-map','2:a','-c:v','libx264','-c:a','aac',base)
        a,b,silent=load(s,[base,fixture(s.folder,1),fixture(s.folder,2,audio=False)])
        f=film('混合',320,180)
        item(f,a,length=1000,reverse=True,offset=1000)
        intro=item(f,a,1000,1000,reverse=True,intro='dissolve',introMs=500)
        intro['mask'].update(type='circle',w=75,h=75)
        intro['grade']['warmth']=4
        item(f,track=2,length=2000,text='原生字幕 Tang',y=36)
        mixed=export(s,f)
        p=mixed['path']
        start,middle,end,edge=pixel(p,.1),pixel(p,1.2),pixel(p,1.76),pixel(p,1.76,20,10)
        assert start[2]>190 and middle[0]>55 and middle[2]>80 and end[0]>180 and max(edge)<20,(start,middle,end,edge)
        samples,peak=sound(s,f,0,2000)
        assert samples[::2]!=samples[1::2] and max(samples)>.1
        emit(maskDissolve=[start,middle,end,edge],stereo=len(samples))
        f=film('编码',320,180)
        item(f,a,length=2000,speed=.5,endSpeed=1.5)
        f=s('studio.create',dict(film=f))
        hw=s('studio.gpu',dict(force=True))
        for codec in ['h264','hevc','wav','mp3','aac']:
            result=out(s,f,180,1180,codec,device='nvenc',bitrate=1.5)
            rows=frames(result['path'])
            assert rows[0]['codec_name']==('pcm_s16le' if codec=='wav' else codec)
            assert abs(float(rows[-1]['duration'])-1)<.11,rows
            if codec in ['h264','hevc']:
                assert len(rows)==2 and rows[0]['nb_read_frames']=='25'
                assert ('nvenc' in result['stats']['encoder'])==hw[codec]
            else:assert len(rows)==1
            emit(codec=codec,duration=rows[-1]['duration'],message=result['message'])
        for changes in [dict(start=-1,end=470),dict(start=1200,end=1100),dict(start=1100,end=2001),dict(start=0,end=100,width=95),dict(start=0,end=100,fps=200)]:
            out(s,f,**changes,fail=True)
        f=film('依赖',320,180)
        item(f,a)
        item(f,b,1000,120,intro='dissolve',introMs=400)
        item(f,b,1120,880,intro='dissolve',introMs=400,introAt=120,offset=120)
        f=s('studio.create',dict(film=f))
        trash(s,b)
        out(s,f,0,1000)
        out(s,f,0,1100,fail=True)
        trash(s,b,True)
        assert len(frames(out(s,f,1120,1360)['path']))==2
        trash(s,a)
        out(s,f,1120,1360,fail=True)
        out(s,f,1120,1360,'wav')
        out(s,f,1400,1800)
        item(f,a,1480,200,1)
        f['tracks'][1]['hidden']=True
        save(s,f)
        out(s,f,1400,1800,fail=True)
        f['tracks'][1]['muted']=True
        save(s,f)
        out(s,f,1400,1800)
        trash(s,a,True)
        f=film('无声素材',320,180)
        item(f,a)
        item(f,silent,track=1)
        f=s('studio.create',dict(film=f))
        trash(s,silent)
        out(s,f,0,1000,'wav')
        out(s,f,0,1000,fail=True)
        trash(s,a)
        out(s,f,0,1000,'wav',fail=True)
        trash(s,a,True)
        emit(dependencyRanges=12,hiddenAudio=True,splitTransition=True)
        f=film('混音',320,180)
        item(f,a)
        item(f,a,length=2000,track=3,kind='audio',duck=True)
        _,peak=sound(s,f,0,1000)
        tail,_=sound(s,f,1000,1500,peak)
        flat,_=sound(s,f,1000,1500)
        assert peak>.06 and level(tail)<level(flat)*.4 and abs(level(tail,40000)-level(flat,40000))<.001,(peak,level(tail),level(flat))
        f['tracks'][0]['muted']=True
        f['items'][1].update(duck=False,fadeIn=400,fadeOut=200)
        samples,_=sound(s,f,0,2000)
        assert level(samples)<level(samples,46000)*.12 and level(samples,len(samples)-960)<level(samples,78000)*.18
        f['tracks'][3]['muted']=True
        assert not any(sound(s,f,0,1000)[0])
        emit(duckingRatio=round(level(tail)/level(flat),3),peak=round(peak,4),fadesAndMute=True)
        queue(s,a)
        batch(s,a)
def queue(s,a):
    f=film('队列',320,180)
    item(f,a,length=2000)
    f=s('studio.create',dict(film=f))
    row=dict(id=f['id'],revision=f['revision'],settings=dict(width=128,height=96,device='cpu'))
    def renders():
        return {j['id'] for j in s('snapshot')['lib']['jobs'] if j['kind']=='render'}
    before=renders()
    for invalid in (dict(id=f['id']),dict(row,revision=None),dict(row,revision='1'),dict(row,revision=2)):
        assert '工程版本已变化' in s('studio.render',dict(rows=[row,invalid]),fail=True)
        assert renders()==before
    jobs=s('studio.render',dict(rows=[row]*3))
    s('jobs.cancel',dict(id=jobs[1]['id']))
    prior=f['items']
    f['items']=[]
    save(s,f)
    one,two,three=[complete(s,j) for j in jobs]
    assert [j['state'] for j in (one,two,three)]==['done','cancelled','done'],(one,two,three)
    assert one['path']!=three['path'] and '版本 1' in three['message'] and frames(one['path'])[0]['height']==96
    f['items']=prior
    save(s,f)
    s('studio.render',dict(rows=[row]),fail=True)
    row['revision']=f['revision']
    s('studio.render',dict(rows=[row],folder=s.root/'person-materials'),fail=True)
    dest=s.folder/'指定导出'
    dest.mkdir()
    jobs=s('studio.render',dict(rows=[row]*3,folder=dest))
    old=dest.rename(s.folder/'原盘')
    dest.mkdir()
    for job in jobs[1:]:
        assert complete(s,job)['state']=='error'
    assert not list(dest.iterdir())
    s('retry_task',dict(id=jobs[-1]['id']),True,fail=True)
    assert not list(dest.iterdir())
    emit(snapshotJobs=3,cancelled=1,collisionSafe=True,retargetBlocked=True)
def batch(s,a):
    def act(action,**opts):
        spec=dict(ids=[a['id']],action=action,start=300,duration=800,width=160,height=80,mute=True,device='cpu')
        spec.update(opts)
        j=s('studio.batch',dict(spec=spec),True)[0]
        asset=next(v for v in s('snapshot')['lib']['assets'] if v['id']==j['asset'])
        assert sha(j['path'])==asset['sha']
        return asset
    img=act('cover')
    assert img['width']==160 and img['height']==80 and img['file'].endswith('.jpg')
    assert Path(s('file',dict(kind='thumb',id=img['id']))).stat().st_size>100
    f=film('封面',240,160)
    item(f,img,kind='image',flipY=True)
    assert len(frames(export(s,f)['path']))==1
    cut=act('video',crop=dict(left=10,right=20,top=10,bottom=5))
    assert not cut['audio'] and cut['kind']=='clip'
    audio=act('audio',codec='aac')
    assert audio['width']==0 and audio['audio']
    short=act('shots',selection=[dict(id=a['id'],start=0,end=440)])
    assert abs(short['duration']-440)<80
    organized=act('organize',pattern='分类后 {序号}')
    assert organized['title']=='分类后 001' and organized['sha']==a['sha']
    for opts in [dict(start=-1),dict(width=63),dict(crop=dict(top=50,bottom=50,left=0,right=0)),dict(maxShots=0)]:
        s('studio.batch',dict(spec=dict(action='video',ids=[a['id']],**opts)),True,fail=True)
    assert not list(s.root.rglob('.tang-stage-*'))
    emit(batch=['cover','image-film','video','audio','shots','organize'],temp=0)
if __name__=='__main__':run()
