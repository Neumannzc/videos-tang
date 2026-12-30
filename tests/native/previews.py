"""Localized preview cache keys, source/byte checks, cancellation and recovery."""
from patterns import *
import concurrent.futures

def arrange(s):
    a,b=load(s,[fixture(s.folder,n,1120,630,duration=5) for n in (0,1)])
    f=film('预览区间',width=960,height=540)
    for i,asset in enumerate([a,b,a]):item(f,asset,i*5000,5000)
    item(f,track=2,start=6200,length=2300,text='山间的风',textRole='subtitle')
    return s('studio.create',dict(film=f))

def check(s):
    f=arrange(s)
    def inspect(**patch):
        return s('studio.previews',dict(dict(film=f,op='status',start=0,end=15000,resolution=480),**patch))
    def render(block,**patch):
        return s('studio.previews',dict(dict(film=f,op='render',resolution=480,**block),**patch))
    p=inspect()
    assert len(p)==3 and not any(x['ready'] for x in p)
    def ready():return [x['ready'] for x in inspect()]
    for r in p:
        b=render(r)
        assert b['ready'] and not b['hit'] and b['id']==r['id']
        meta=frames(s('file',dict(id=b['id'])))
        assert int(meta[0]['nb_read_frames'])==125 and len(meta)==2
    s.kill()
    s.start()
    assert ready()==[True]*3
    assert all(render(r)['hit'] for r in p)
    f['name']='换名'
    f['markers'].append(dict(at=5200,name='切点'))
    f['tracks'][0]['locked']=True
    assert ready()==[True]*3
    f['items'][3]['text']='已编辑'
    assert ready()==[True,False,True]
    s('studio.previews',dict(p[1],film=f,op='render',resolution=480),fail=True)
    out=render(inspect()[1])
    assert out['id']!=p[1]['id'] and ready()==[True]*3
    f['items'][0]['gain']=57
    assert ready()==[False,True,True]
    f['items'][0]['gain']=100
    assert ready()==[True]*3
    assert not any(r['ready'] for r in inspect(resolution=960))
    src=Path(s('file',dict(id=p[2]['id'])))
    digest=sha(src)
    with src.open('r+b') as fp:
        fp.seek(31);v=fp.read(1);fp.seek(31);fp.write(bytes([v[0]^1]))
    assert ready()==[True,True,False]
    s('file',dict(id=p[2]['id']),fail=True)
    assert not render(p[2])['hit'] and digest==sha(src)
    emit(case='preview-cache',seconds=15,blocks=3,reopened=True,renameReused=3,subtitleInvalidated=[1],gainInvalidated=[0],corruptionRecovered=True)
    target=inspect(resolution=960)[0]
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        future=pool.submit(s.raw,dict(id=1,method='studio.previews',params=dict(target,op='render',film=f,resolution=960)))
        time.sleep(.045)
        s('studio.previews',dict(stop=True))
        assert not future.result()['ok']
    assert not inspect(resolution=960)[0]['ready']
    # A range can leave as little as a single millisecond after a tile.
    last=inspect(end=5001)[-1]
    assert last['start']==5000 and last['end']==5001
    movie=render(last)
    assert int(frames(s('file',dict(id=movie['id'])))[0]['nb_read_frames'])==1
    s('studio.previews',dict(film=f,op='status',resolution=480,start=5,end=5),fail=True)
    s('cache.clear')
    assert ready()==[False]*3
    emit(case='cancel-preview',cancelled=True,cleared=3,oneMillisecondFinalFrame=True)

if __name__=='__main__':
    with Service() as s:check(s)
