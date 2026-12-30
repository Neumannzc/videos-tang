"""Check eight queries against deterministic vectors.
The native clock includes the Unix socket roundtrip and JSON response."""
from harness import *
import base64,sqlite3,struct,math,statistics
def digest(data):
    return hashlib.sha256(data).hexdigest()
def seed(db,root,keys,assets=100):
    state=2872026
    def unit():
        nonlocal state
        values=[]
        for _ in range(512):
            state=(state*1664525+1013904223) & 0xffffffff
            values.append(state/4294967296-.5)
        norm=math.hypot(*values)
        return struct.pack('<512f',*(round(v/norm,5) for v in values))
    target=unit()
    engine=keys['vision']+'/-'
    query=digest((keys['text']+'/text/旅行').encode())
    db.execute("INSERT INTO cached_steps VALUES(?,'query',?)",(query,base64.b64encode(target).decode()))
    for n in range(assets):
        rel=f'videos-materials/{n}.mp4'
        file=root/rel
        file.write_text(f'source {n}')
        ident=f'{n+1:032x}'
        a=dict(id=ident,kind='raw',file=rel,title=str(n),sha=sha(file),duration=200000,width=640,height=360,
               created=n,size=file.stat().st_size,stamp=file.stat().st_mtime_ns/1e6)
        db.execute('INSERT INTO assets VALUES(?,?,NULL,?,?,0,?)',(ident,rel,a['sha'],n,encode(a)))
        summary=dict(asset=ident,sha=a['sha'],at=1,vision=True,voice=False,category='城市',tags=[],clips=100)
        shots=[dict(start=i*2000,end=(i+1)*2000,hash=f'{n}-{i}',label='风景',tags=['风景'],dark=False,blur=False,id=f'{(n+1)*1000+i:032x}') for i in range(100)]
        db.execute('INSERT INTO insights VALUES(?,?,?)',(ident,encode(dict(summary,shots=shots,subtitles=[])),encode(summary)))
        db.execute('INSERT INTO shot_sets VALUES(?,?,?,30,1,0)',(ident,a['sha'],engine))
        db.executemany("INSERT INTO shots VALUES(?,?,?,?,?,'风景','[\"风景\"]','',0,0,0.5,NULL,NULL,NULL,?)",
                       ((r['id'],ident,r['start'],r['end'],r['hash'],target if n==i else unit()) for i,r in enumerate(shots)))
    db.commit()
    db.execute('pragma wal_checkpoint(truncate)')
    db.execute('vacuum')
    db.execute('pragma wal_checkpoint(truncate)')
def query(s,assets,file,page):
    s.start()
    expected={'query':'旅行','options':dict(max=24,unique=True,clean=True)}
    runs=[]
    for n in range(8):
        start=time.perf_counter()
        hits=s('semantic_search',expected)
        runs.append(round((time.perf_counter()-start)*1000,1))
        assert len(hits)==24 and all(h['start']==int(h['title'])*2000 and h['semantic']>.99 for h in hits),hits[:2]
    rss=next(int(r.split()[1]) for r in Path(f'/proc/{s.process.pid}/status').read_text().splitlines() if r.startswith('VmHWM'))
    emit(shots=assets*100,ms=runs,medianWarmMs=statistics.median(runs[1:]),databaseBytes=file.stat().st_size,maxRssKiB=rss,pageBytes=page)
    s('shutdown');s.process.wait(timeout=10);s.kill()
    return hits
def run(assets=100,compare=False):
    with Service() as s:
        enable_models(s,'clip-int8')
        s.info=s('info')
        s('shutdown');s.process.wait(timeout=10);s.kill()
        file=s.root/'.tang-workspace/index.sqlite'
        db=sqlite3.connect(file)
        seed(db,s.root,s.info["analysisVersions"],assets);db.close()
        if compare:
            previous=None
            for page in [4096,8192,16384,32768,32768,16384,8192,4096]:
                db=sqlite3.connect(file)
                db.execute('PRAGMA journal_mode=DELETE')
                db.execute('PRAGMA page_size='+str(page))
                db.execute('VACUUM')
                assert db.execute('PRAGMA page_size').fetchone()[0]==page
                db.close()
                result=query(s,assets,file,page)
                assert previous is None or result==previous
                previous=result
        else:
            db=sqlite3.connect(file)
            page=db.execute('PRAGMA page_size').fetchone()[0]
            db.close()
            query(s,assets,file,page)
if __name__=='__main__':
    import argparse
    p=argparse.ArgumentParser()
    p.add_argument('--assets',type=int,choices=[100,1000],default=100)
    p.add_argument('--compare-pages',action='store_true')
    options=p.parse_args()
    run(options.assets,options.compare_pages)
