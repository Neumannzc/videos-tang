"""Prove packet identity, presentation order and sync, including fallback."""
from patterns import *
from bisect import bisect_left


def plate(s,fps=25,audio=True,codec='libx264'):
    title=f'编号测试-{fps}-{audio}-{codec}.mp4'
    path=s.folder/title
    rate='30000/1001' if fps==29 else str(fps)
    hz=30 if fps==29 else fps
    n=hz*8
    raw=b''.join((bytes([255,0]+[255*((i+1)>>j&1) for j in range(16)]+[255,255]))*12 for i in range(n))
    args=[FFMPEG,'-nostdin','-y','-v','error','-f','rawvideo','-pix_fmt','gray','-video_size','20x12','-framerate',rate,'-i','pipe:0']
    if audio:args+=['-f','lavfi','-i',f'aevalsrc=if(lt(mod(t\\,1)\\,0.025)\\,sin(2*PI*1000*t)*0.4\\,0):s=48000:d=8','-c:a','aac']
    if codec=='libx265':args+=['-x265-params','pools=2:log-level=error:open-gop=0']
    args+=['-c:v',codec,'-vf','scale=640:360:flags=neighbor,format=yuv420p','-bf','3','-g',str(2*hz),
           '-keyint_min',str(2*hz),'-sc_threshold','0','-threads','3','-filter_threads','2','-preset','veryfast',path]
    checked(args,input=raw)
    return path

def hashes(path,stream):
    data=checked([FFPROBE,'-v','error','-select_streams',stream,'-show_packets','-show_data_hash','sha256','-show_entries','packet=pts_time,data_hash','-of','json',path])
    return [(round(float(p['pts_time'])*1000,4),p['data_hash']) for p in json.loads(data)['packets']]

def cut(s,a,start,end,**patch):
    edits=dict(source=a['id'],start=start,end=end,mode='original',title=f"{a['title']} {start}-{end}",category='我的选段',boxes=[],quickCut=True)
    edits.update(patch)
    return s('edit',dict(edit=edits),True)

def inspect(s,a,start,end):
    return s('clip.check',dict(source=a['id'],sha=a['sha'],start=start,end=end,mode='original',boxes=[]))

def prove(s,a,result,first,count):
    assert result['state']=='done' and result['quickCut']['copied'],result
    path=result['path']
    base=s.root/a['file']
    assert codes(path)==list(range(first,first+count))
    original=hashes(base,'v:0')
    after=hashes(path,'v:0')
    assert [v for _,v in original[first:first+count]]==[v for _,v in after]
    assert len(after)==count
    record=dict(source=a['codec'],fps=a['fps'],videoPackets=count,byteIdentical=True,first=first,last=first+count-1)
    if a['audio']:
        stamps=pulses(path)
        assert len(stamps)==4 and max(abs(t-1000*i) for i,t in enumerate(stamps))<24,stamps
        original=hashes(base,'a:0')
        after=hashes(path,'a:0')
        entry=bisect_left([t for t,_ in original],result['quickCut']['start']+after[0][0]-.6)
        assert [v for _,v in original[entry:entry+len(after)]]==[v for _,v in after]
        info=json.loads(checked([FFPROBE,'-v','error','-select_streams','a:0','-show_streams','-of','json',path]))['streams'][0]
        record.update(audioPackets=len(after),pulsesMs=stamps,tailMs=result['quickCut']['audioTailMs'],
                      hz=int(info['sample_rate']),channels=info['channels'])
    emit(case='stream-copy',**record)

def test():
    with Service() as s:
        src=plate(s)
        a,b,c,d=load(s,[src,plate(s,60),plate(s,29,False),plate(s,25,False,'libx265')])
        for x,l,r,first,count in [(a,2000,6000,50,100),(a,4000,8000,100,100),(a,0,4000,0,100),
                                  (b,2000,6000,120,240),(c,2002,6006,60,120),(d,2000,6000,50,100)]:
            p=inspect(s,x,l,r)
            assert p['eligible'] and p['previousKey']==l,p
            prove(s,x,cut(s,x,l,r),first,count)
        stereo=s.folder/'双声道.mov'
        ff('-i',src,'-c:v','copy','-c:a','aac','-ar','44100','-ac','2',stereo)
        vfr=s.folder/'变帧率.mp4'
        ff('-i',src,'-vf',"select='not(eq(mod(n,4),0))'",'-fps_mode','vfr','-c:v','libx264','-an',vfr)
        mov,var=load(s,[stereo,vfr])
        assert inspect(s,mov,2000,6000)['eligible']
        prove(s,mov,cut(s,mov,2000,6000),50,100)
        check=inspect(s,var,0,var['duration'])
        assert var['variable'] and not check['eligible'] and '固定帧率' in check['reason'],check
        assert inspect(s,a,2200,4000)['previousKey']==2000
        assert inspect(s,a,2000,5250)['previousEndKey']==4000
        s('clip.check',dict(source=a['id'],sha='0'*64),fail=True)
        plain=cut(s,a,2200,4000)
        assert not plain['quickCut']['copied'] and '入点' in plain['message']
        assert codes(plain['path'])==list(range(55,100))
        filtered=cut(s,a,2000,4000,mode='crop',boxes=[[0,0,8,12]],title='已裁剪')
        filtered_video=frames(filtered['path'])[0]
        assert not filtered['quickCut']['copied'] and (filtered_video['width'],filtered_video['height'])==(640,348),filtered
        spec=dict(ids=[a['id']],action='shots',quickCut=True,selection=[dict(id=a['id'],start=l,end=r) for l,r in [(2000,6000),(2000,4660)]])
        batch=s('studio.batch',dict(spec=spec),True)
        assert [x['quickCut']['copied'] for x in batch]==[True,False],batch
        assert codes(batch[0]['path'])==list(range(50,150)) and '出点' in batch[1]['message']
        resize=s('studio.batch',dict(spec=dict(ids=[a['id']],action='video',quickCut=True,width=320,duration=4000)),True)[0]
        assert not resize['quickCut']['copied'] and frames(resize['path'])[0]['width']==320
        again=s('studio.batch',dict(spec=dict(ids=[batch[0]['asset']],action='video',quickCut=True,duration=2000)),True)[0]
        assert again['quickCut']['copied']
        assets={x['id']:x for x in s('snapshot')['lib']['assets']}
        assert assets[batch[0]['asset']]['clip']['source']==a['id']
        assert all(not assets[x['asset']].get('clip') for x in [again,resize,batch[1]])
        assert sha(src)==sha(s.root/a['file'])
        emit(case='fallback',vfrRejected=True,derivedHandled=True,requestedStart=2200,actualStartFrame=55,filtered=True,resize=True,batch=[x['message'] for x in batch])
if __name__=='__main__':test()
