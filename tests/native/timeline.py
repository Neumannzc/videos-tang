"""Native timestamp, output frame order and pulse alignment acceptance tests."""
from patterns import *
import concurrent.futures

def check_codes(key,path,pts,offset,length,step=40):
    actual=codes(path,key=='rotate')
    want=[expected(pts,offset+ms) for ms in range(0,length,step)]
    errors=[(n,a,w) for n,(a,w) in enumerate(zip(actual,want)) if a!=w]
    assert not errors and len(actual)==len(want),(key,len(actual),len(want),errors[:20])
    ticks=pulses(path)
    marks=[n*step for n,x in enumerate(actual) if x%25==0 and (n==0 or actual[n-1]!=x)]
    assert len(ticks)==len(marks),(ticks,marks)
    error=max(abs(t-m) for t,m in zip(ticks,marks))
    assert error<=step,(marks,ticks)
    return dict(frames=len(actual),mismatch=len(errors),pulses=len(marks),syncMs=error)

def run(s):
    files=[folder()/(k+'.mp4') for k in CASES]
    assets=load(s,files)
    for key,a in zip(CASES,assets):
        pts=stamps(key)
        offset={'long':629000,'gop':18000}.get(key,0)
        length=4000
        rotated=key=='rotate'
        f=film(key,*((360,640) if rotated else (640,360)))
        i=item(f,a,length=length,offset=offset)
        if key=='vfr':assert a['variable'],a
        if rotated:assert a['rotation']==90 and a['width']==720,a
        t=time.perf_counter()
        r=export(s,f)
        emit(key=key,operation='export',pathway=r['stats']['engine'],**check_codes(key,r['path'],pts,offset,length))
        v=s('studio.monitor',dict(film=f,at=0,length=length,resolution=640))
        path=s("file",dict(id=v['id']))
        emit(key=key,operation='monitor',pathway=v['stats']['engine'],**check_codes(key,path,pts,offset,length))
        intervals=[]
        for ms in (0,40,280,600,960,1000,1720,2080,3280,3960):
            t=time.perf_counter()
            frame=s('studio.scrub',dict(film=f,at=ms,resolution=640))
            path=s("file",dict(id=frame['id'],kind='scrub'))
            intervals.append(round((time.perf_counter()-t)*1000))
            out=codes(path,rotated)
            assert out==[expected(pts,offset+ms)],(key,ms,out,expected(pts,offset+ms))
        emit(key=key,operation='scrub',ms=intervals,verified=len(intervals))
    a=assets[2]
    for name,start_rate,end_rate,rev in [('reverse',1,1,True),('slow-fast',.5,1.5,False),('reverse-ramp',.5,1.5,True),('fast',2,2,False)]:
        f=film(name)
        i=item(f,a,length=2000,offset=8000,speed=start_rate,endSpeed=end_rate,reverse=rev)
        out=export(s,f)
        actual=codes(out['path'])
        delta=lambda t:start_rate*t+(end_rate-start_rate)*t*t/4000
        want=[math.floor((8000+(delta(2000)-delta(t)-.001 if rev else delta(t)))/40+1e-7) for t in range(0,2000,40)]
        assert actual==want,(name,actual,want)
        emit(operation=name,verified=len(actual),engine=out['stats']['engine'])
    f=film('多轨')
    i=item(f,assets[1],length=1150)
    j=item(f,assets[2],start=1150,length=1350,intro='dissolve',introMs=440,offset=19000)
    k=item(f,assets[4],track=1,start=960,length=770,x=-20,scale=42,opacity=90)
    k['mask'].update(type='circle',soft=5)
    k['grade'].update(warmth=20,saturation=119,contrast=10)
    item(f,track=2,start=300,length=1900,text='一秒钟 · 25 帧',y=30)
    item(f,assets[2],track=3,kind='audio',length=2500,offset=2000,duck=True,gain=55)
    result=export(s,f)
    assert int(frames(result['path'])[0]['nb_read_frames'])==63
    emit(operation='layers-cpu',stats=result['stats'])
    gpu=export(s,f,device='auto')
    assert int(frames(gpu['path'])[0]['nb_read_frames'])==63
    emit(operation='layers-auto',stats=gpu['stats'])
    durable=s('studio.monitor',dict(film=f,at=0,length=2500))
    warm=s('studio.monitor',dict(film=f,at=0,length=2500))
    assert warm['stats']['hits']==warm['stats']['segments'] and warm['stats']['hits']>0,warm
    emit(operation='monitor-repeat',stats=warm['stats'])
    with concurrent.futures.ThreadPoolExecutor(2) as p:
        pending=p.submit(s.raw,dict(id=1,method="studio.monitor",params=dict(film=f,at=30)))
        time.sleep(.04)
        s("studio.monitor",dict(stop=True))
        assert not pending.result()['ok']
    emit(operation='cancel-monitor',verified=True)

if __name__=='__main__':
    with Service() as s:
        run(s)
