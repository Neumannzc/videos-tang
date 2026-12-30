"""Quick cuts, protected preview tokens, recovery, recording and derived media."""
from patterns import *
import sqlite3,shutil
def replace(file):
    m=file.stat()
    with file.open("r+b") as stream:
        first=stream.read(1)
        stream.seek(0)
        stream.write(bytes([first[0]^0x0a]))
    os.utime(file,ns=(m.st_atime_ns,m.st_mtime_ns))
def test_cut():
    with Service() as s:
        src=fixture(s.folder,width=640,height=360,duration=2.4)
        vfr,rot,cover=[s.folder/f for f in ['vfr.mp4','rot.mp4','原图.png']]
        ff('-i',src,'-vf',"scale=321:181,format=yuv444p,select='if(lt(t,1),1,not(mod(n,3)))'",'-fps_mode','vfr','-c:v','libx264','-threads','2','-c:a','copy',vfr)
        ff('-display_rotation:v:0','90','-i',vfr,'-map','0','-c','copy',rot)
        ff('-i',src,'-frames:v','1',cover)
        a,img=load(s,[rot,cover])
        assert (a['width'],a['height'])==(181,321) and 10<a['fps']<24 and a['variable'],a
        project=s('project',dict(op='create',name='我的选段'))
        edit=dict(source=a['id'],start=160,end=1760,title='多选区',category='竖屏',sub='人物',project=project,mode='repair',boxes=[[0,0,14,14],[168,296,14,26],[40,280,20,12]])
        def cut(compare=False,fail=False,**kw):
            return s('edit',dict(edit={**edit,**kw},compare=compare),wait=True,fail=fail)
        for opts in [dict(source=img['id']),dict(start=1800),dict(boxes=[]),dict(boxes=[[1,2,2,3]]),
                     dict(boxes=[[2,2,20,10],[4,4,10,6]]),dict(boxes=[[14,14,1920,1080]]),dict(mode='unknown')]:
            cut(fail=True,**opts)
        j=cut(True)
        assert j['ready'] and set(j['variants'])=={'repair','original','crop'},j
        for mode,token in j['variants'].items():
            path=Path(s('file',dict(id=token)))
            v,audio=frames(path)
            assert v['height']==(266 if mode=='crop' else 322) and v['width']==182
            assert abs(float(v['duration'])-1.6)<.15 and audio['codec_name']=='aac',(v,audio)
        assert '变化' in cut(review=j['id'],start=180,fail=True)
        path=Path(s('file',dict(id=j['variants']['repair'])))
        replace(path)
        s('file',dict(id=j['variants']['repair']),fail=True)
        assert '变化' in cut(review=j['id'],fail=True)
        s('discard',dict(id=j['id']))
        assert not path.parent.exists()
        cut(review=j['id'],fail=True)
        j=cut(True)
        which=j['variants']['repair']
        saved=cut(review=j['id'])
        s('file',dict(id=which),fail=True)
        snap=s('snapshot')['lib']
        clip=next(z for z in snap['assets'] if z['id']==saved['asset'])
        assert clip['clip']['boxes']==edit['boxes'] and clip['clip']['source']==a['id'] and clip['clip']['sourceHash']==sha(rot)
        assert clip['id'] in snap['projects'][0]['assets'] and clip['sha']==j['variantHashes']['repair']
        cut(source=clip['id'],fail=True)
        cut(fail=True)
        s('asset',dict(op='trash',id=a['id']))
        row=next(r for r in s('snapshot')['lib']['assets'] if r['id']==a['id'])
        s('trash.purge',dict(id=a['id'],trashed=row['trashed']),fail=True)
        s('asset',dict(op='restore',id=a['id']))
        assert sha(rot)==a['sha']
        w=s('wave',dict(id=a['id'],start=100,span=1000))
        assert len(w)==1100 and max(w)>6
        assert s('wave',dict(id=img['id'],start=0,span=100))==[]
        s('wave',dict(id=a['id'],start=0,span=180001),fail=True)
        proxy=lambda:s('proxy',dict(id=a['id']),True)
        assert proxy()['state']=='done'
        p=Path(s('file',dict(id=a['id'],kind='proxy')))
        original=sha(p)
        replace(p)
        s('file',dict(id=a['id'],kind='proxy'),fail=True)
        assert proxy()['state']=='done' and sha(p)==original
        assert s('storage.usage')['cache']>p.stat().st_size
        j=cut(True)
        tmp=Path(s('file',dict(id=j['variants']['original'])))
        tmp.unlink()
        s('shutdown');s.process.wait(10);s.kill()
        db=sqlite3.connect(s.root/'.tang-workspace/index.sqlite')
        with db:db.execute("update jobs set data=json_set(data,'$.state','running') where id=?",(j['id'],))
        db.close()
        s.start()
        row=s('task_status',dict(id=j['id']))[0]
        assert row['state']=='interrupted' and not row['ready'] and 'variants' not in row and 'resume' not in row
        assert s('retry_task',dict(id=row['id']),True)['ready']
        s('cache.clear')
        assert not p.exists() and sha(s.root/clip['file'])==clip['sha']
        emit(cut=['vfr','rotation','odd-size','original','repair','crop','source-pinned','trim-guard'],badReview=True,
             proxyRepair=True,staleReviewRecovery=True,peaks=len(w))
def changed_during_encode():
    with Service() as s:
        f=fixture(s.folder,0,1920,1080,6)
        a,=load(s,[f])
        path=s.root/a['file']
        r=dict(source=a['id'],start=20,end=5500,title='中断',category='临时',mode='original',boxes=[])
        task=s('edit',dict(edit=r))
        until(lambda:list((s.root/'person-materials').glob('.tang-stage-*/cut.mp4')),timeout=9,delay=.005)
        replace(path)
        j=until(lambda:s('task_status',dict(id=task['id']))[0],lambda v:v['state'] not in ('running','queued'))
        assert j['state']=='error' and len(s('snapshot')['lib']['assets'])==1,j
        assert sha(f)==a['sha'] and not list((s.root/'person-materials').iterdir())
        emit(replacedMidEncode=j['message'],partial=0)
def record():
    with Service() as s:
        p=s.folder/'data/tang-video/native/recordings'
        p.mkdir(mode=0o700,exist_ok=True)
        src=p/uid()
        ff('-f','lavfi','-i','sine=frequency=440:duration=1','-c:a','libopus','-f','webm',src)
        s('studio.record',dict(path=fixture(s.folder)),fail=True)
        a=s('studio.record',dict(path=src))
        assert a['kind']=='clip' and a['audio'] and not a['width'] and a['codec']=='pcm_s16le' and abs(a['duration']-1000)<20,a
        f=film()
        item(f,a,track=3)
        raw=s("studio.sound",dict(film=f,start=0,end=1000))
        import base64
        samples=array('f',base64.b64decode(raw['samples']))
        assert len(samples)==96000 and .01<max(samples)<.4
        assert samples[::2]==samples[1::2]
        emit(record=a['codec'],rate=len(samples)//2,peak=round(max(samples),4))
if __name__=='__main__':
    test_cut()
    changed_during_encode()
    record()
