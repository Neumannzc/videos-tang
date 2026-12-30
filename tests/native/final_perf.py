"""Whole exports of a numbered 1080p workload or the repository's 467 s example.
The tool reads the chosen input and keeps no rendered media after the run.
"""
from patterns import *
from studio import out,save
from final_reuse import digest
import argparse,re,statistics


def load_source(s,real):
    if real:
        path=ROOT/'materials/处理示例/经典表情包出处合集/局部修复版.mp4'
        return path,1024,576,467040
    src=s.folder/'numbered.mp4'
    ff('-i',folder()/'uhd.mp4','-f','lavfi','-i','testsrc2=s=1920x720:r=25:d=12',
        '-filter_complex','[0:v]scale=1920:1080[base];[base][1:v]overlay=x=0:y=360[v]',
        '-map','[v]','-map','0:a','-c:v','libx264','-crf','17','-preset','veryfast','-threads','4',
        '-g','50','-sc_threshold','0','-c:a','copy',src)
    assert codes(src)==list(range(300))
    return src,1920,1080,12000


def rss(pid):
    total=0
    todo=[pid]
    seen=set()
    while todo:
        pid=todo.pop()
        if pid in seen:continue
        seen.add(pid)
        proc=Path('/proc')/str(pid)
        try:
            total+=int((proc/'statm').read_text().split()[1])*os.sysconf('SC_PAGE_SIZE')
            for children in (proc/'task').glob('*/children'):
                try:todo.extend(map(int,children.read_text().split()))
                except OSError:pass
        except (OSError,ValueError,IndexError):pass
    return total


def measure(s,f,end,mode,device):
    event=threading.Event()
    mem=[]
    def sample():
        while not event.is_set():
            mem.append(rss(s.process.pid))
            event.wait(.08)
    observer=threading.Thread(target=sample,daemon=True)
    observer.start()
    try:
        start=time.perf_counter()
        j=out(s,f,0,end,device=device,reuse=mode)
        ms=round((time.perf_counter()-start)*1000,1)
    finally:event.set();observer.join()
    cache=s.root/'.tang-workspace/cache/segments'
    size=sum(p.stat().st_size for p in cache.glob('final-*.mp4'))
    stats=j['stats']
    assert bool(stats.get('verifiedReuse'))==mode,stats
    assert stats['frames']==end//40
    return Path(j['path']),dict(wallMs=ms,peakTreeRssMiB=round(max(mem)/2**20,1),cacheBytes=size,
        sizeBytes=Path(j['path']).stat().st_size,stats=stats)


def similarity(a,b,frames,dir):
    path=dir/'quality.txt'
    ff('-i',a,'-i',b,'-filter_complex',f'[0:v][1:v]ssim=stats_file={path}','-an','-f','null','-')
    scores=list(map(float,re.findall(r'All:([0-9.]+)',path.read_text())))
    assert len(scores)==frames
    seams=[scores[j] for k in range(100,frames,100) for j in (k-1,k) if j<frames]
    return dict(meanSSIM=round(statistics.mean(scores),6),minSSIM=min(scores),minSeamSSIM=min(seams))


def inspect(path,end,card):
    pts=json.loads(checked([FFPROBE,'-v','error','-select_streams','v:0','-show_entries','packet=pts_time,dts_time','-of','json',path]))['packets']
    assert sorted(round(float(x['pts_time'])*1000) for x in pts)==list(range(0,end,40))
    assert all(float(a['dts_time'])<float(b['dts_time']) for a,b in zip(pts,pts[1:]))
    report=dict(verifiedPackets=len(pts),continuous=True)
    if card:
        assert codes(path)==list(range(end//40))
        ticks=pulses(path)
        assert len(ticks)==end//1000
        report['pulseErrorMs']=round(max(abs(t-n*1000) for n,t in enumerate(ticks)),3)
        assert report['pulseErrorMs']<=40
    return report


def test(s,device,real,iteration):
    src,w,h,end=load_source(s,real)
    a,=load(s,[src])
    f=film('整片重复交付测试',w,h)
    item(f,a,length=end)
    for k in range(0,end-3400,4000):
        item(f,track=2,start=k+400,length=2900,text=f'第 {k//4000+1} 段字幕',textRole='subtitle',y=31)
    f=s('studio.create',dict(film=f))
    capability=s('studio.gpu',dict(force=True))
    emit(case='fixture',width=w,height=h,duration=end,frames=end//40,real=real,sha256=a['sha'],revision=f['revision'],
         device=device,nvenc=capability.get('h264'),effects=capability.get('effects'),iteration=iteration)
    refs={}
    times=[[],[]]
    for ix,case in enumerate(['first','same','caption','gain']):
        if case=='caption':f['items'][len(f['items'])//2]['text']='复核之后修改这一句'
        if case=='gain':f['items'][0]['gain']=70
        if ix>=2:save(s,f)
        results={}
        for mode in ([False,True] if (ix+iteration)%2==0 else [True,False]):
            path,report=measure(s,f,end,mode,device)
            st=report['stats']
            if mode:
                assert st['videoHit']==(case in ('same','gain')),st
                assert st['segments']-st['hits']==(st['segments'] if case=='first' else 1 if case=='caption' else 0),st
            results[mode]=(path,report)
            times[mode].append(report['wallMs'])
            emit(case=case,reuse=mode,device=device,real=real,iteration=iteration,**report)
        (p,base),(q,opt)=results[False],results[True]
        assert base['stats']['encoder']==opt['stats']['encoder']
        audio=digest(p,'a')
        assert audio==digest(q,'a')
        video=digest(q)
        if case=='same':assert (video,audio)==refs['first']
        if case=='caption':assert video!=refs['first'][0] and audio==refs['first'][1]
        if case=='gain':assert video==refs['caption'][0] and audio!=refs['caption'][1]
        refs[case]=(video,audio)
        metrics=similarity(p,q,end//40,s.folder) if case in ('first','caption') else {}
        inspect(p,end,not real)
        emit(case='verify-'+case,device=device,iteration=iteration,audioEqual=True,**inspect(q,end,not real),**metrics)
    three=[sum(t[j] for j in [0,2,3]) for t in times]
    four=[sum(t) for t in times]
    emit(case='sum',device=device,real=real,iteration=iteration,regularMs=times[0],reuseMs=times[1],threeMs=three,fourMs=four,
        gain3=round(100*(1-three[1]/three[0]),2),gain4=round(100*(1-four[1]/four[0]),2))
    assert sha(src)==a['sha']


if __name__=='__main__':
    cli=argparse.ArgumentParser()
    cli.add_argument('--real',action='store_true')
    cli.add_argument('--device',choices=['cpu','auto','both'],default='both')
    cli.add_argument('--rounds',type=int,default=1)
    cli.add_argument('--start-index',type=int,default=0)
    args=cli.parse_args()
    for i in range(args.start_index,args.start_index+args.rounds):
        for d in (['cpu','auto'] if args.device=='both' else [args.device]):
            with Service() as s:test(s,d,args.real,i)
