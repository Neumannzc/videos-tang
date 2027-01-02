"""Deterministic fixtures for the site boundary of the collection path."""
from harness import *
from contextlib import contextmanager

def work(number,part=1):
    return f'BV{number:010}:'+str(part)
def link(number,part=1):
    return work(number,part).removesuffix(':1')

class Platform:
    def __init__(self,folder):
        self.folder=folder
        self.cfg=dict(lists={},media={},failed=[],limited=[],slow=[])
        self.save()
    def save(self):
        (self.folder/'peer.json').write_text(encode(self.cfg))
    def add(self,index,title,topic=None,part=1,clip=None,**kwargs):
        path=clip or fixture(self.folder,index)
        key=work(index,part)
        self.cfg['media'][key]=dict(asset=path.name,title=title,**kwargs)
        if topic:
            self.cfg['lists'].setdefault(topic,[]).append(key)
        self.save()
        return key
    def trace(self,op='download'):
        path=self.folder/'trace.jsonl'
        rows=list(map(json.loads,path.read_text().splitlines())) if path.exists() else []
        return [row.get('key',row.get('query')) for row in rows if row['op']==op]
@contextmanager
def site():
    # A shipping build ignores TANG_TEST_PLATFORM. Check before even
    # starting the service so a fixture can never fall back to a live site.
    peer_code=Path(__file__).with_name('platform_peer.py').read_bytes()
    engine=(BIN/'tangd').read_bytes()
    if (b'TANG_TEST_PLATFORM' not in engine or peer_code not in engine
            or b'network disabled during platform regression' not in peer_code):
        raise SystemExit('站点模拟只能使用当前源码的专用离线验收引擎，请运行 npm run test:faults')
    with tempfile.TemporaryDirectory(prefix='tang-site-',dir='/tmp') as d:
        folder=Path(d)
        peer=Platform(folder)
        with Service(folder,extras={'TANG_TEST_PLATFORM':str(folder)}) as s:
            s('runtime.configure',{'action':'enable'})
            yield s,peer
def finish(s,batch):
    return until(lambda:s("task_status",dict(batch=batch)),lambda rows:bool(rows) and all(j['state'] not in ('running','queued') for j in rows))

def test():
    with site() as (s,p):
        k=p.add(1,'街景','城市',part=2)
        assert s('inspect',dict(links=[k]))[0]['page']==2
        assert s('bili_search',dict(kind='keyword',query='城市'))[0]['page']==2
        out=s("submit_download",dict(links=[k],height=720),wait=True)[0]
        assert out['state']=='done',out
        assert p.trace()==[k]
        out2=s("submit_download",dict(links=[k]),wait=True)[0]
        assert out2['asset']==out['asset'] and p.trace()==[k]
        hits=s('library_search',dict(keyword='街景'))
        assert len(hits)==1 and hits[0]['page']==2
        other=p.add(2,'错误分 P',part=3,redirect='BV0000000002_p2')
        err=s.raw(dict(method='submit_download',params=dict(links=[other]),wait=True))['result'][0]
        assert err['state']=='error' and len(s('library_search'))==1,err
        limit=p.add(3,'作品限流')
        skipped=p.add(4,'不应下载')
        p.cfg['limited'].append(limit)
        p.save()
        results=s.raw(dict(method="submit_download",params=dict(links=[limit,skipped]),wait=True))['result']
        assert [r['state'] for r in results]==['error','cancelled'] and skipped not in p.trace(),results
        emit(identity=True,page=2,reuse=True,mismatch=err.get('message'),rateLimit=[r['state'] for r in results])
if __name__=='__main__':test()
