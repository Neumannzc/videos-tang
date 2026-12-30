"""Measure project-grid readiness on identical, cold workspaces under private Xvfb."""
from pathlib import Path
import argparse,ctypes,os,struct,tempfile,time,statistics
from desktop import UI,emit
from harness import RES
import webdriver
from patterns import BIN,film,item,fixture,Service,load,until


class Opens:
    """Watch the test workspace's media subdirectories only."""
    def __init__(self,root):
        c=ctypes.CDLL(None)
        self.fd=c.inotify_init1(os.O_NONBLOCK|os.O_CLOEXEC)
        assert self.fd>=0
        for p in [root,*root.rglob('*')]:
            if p.is_dir():assert c.inotify_add_watch(self.fd,os.fsencode(p),0x20)>=0
    def opened(self):
        files=set()
        while True:
            try:data=os.read(self.fd,65536)
            except BlockingIOError:return len(files)
            k=0
            while k<len(data):
                _,_,_,n=struct.unpack_from('iIII',data,k)
                k+=16
                name=data[k:k+n].rstrip(b'\0')
                if name.endswith(b'.mp4'):files.add(name)
                k+=n
    def close(self):os.close(self.fd)


def scenario(d,binary,count,old,iteration,shots):
    webdriver.BIN=binary
    root=d.parent/'workspace'
    def thumbs():return len(list((root/'.tang-workspace/cache/thumb').glob('*.jpg')))
    with UI(d,root,environment={'TANG_RESOURCES':str(binary/'resources' if old else RES),'TANG_IDLE_SECONDS':'1'}) as w:
        w.ready()
        pid=w.api('video.info')['pid']
        w.api('cache.clear')
        w.size(1420,920)
        watch=Opens(root/'videos-materials')
        try:
            assert thumbs()==0
            data=w.async_js("""
              const frame=()=>new Promise(requestAnimationFrame), t=performance.now()
              query('[data-app=projects]').click()
              while(!query('.fm-info')||document.querySelectorAll('.fm-card').length!==arguments[0]){
                await frame()
                if(performance.now()-t>20000)throw Error('Project list did not load')
              }
              await frame()
              const first=performance.now()-t
              const grid=query('.fm-cards').getBoundingClientRect()
              const visible=[...document.querySelectorAll('.fm-thumb img')].filter(el=>{
                const r=el.getBoundingClientRect()
                return r.top<grid.bottom&&r.bottom>grid.top
              })
              while(visible.some(el=>!el.complete)){
                await frame()
                if(performance.now()-t>30000)throw Error('Thumbnail requests timed out')
              }
              await frame()
              return {cardsMs:first,settledMs:performance.now()-t,visible:visible.length,ready:visible.filter(el=>el.naturalWidth>0).length}
            """,count)
            time.sleep(.35)
            assert data['visible']>0
            opened=watch.opened()
            generated=thumbs()
            emit(case='project-grid',version='base' if old else 'final',iteration=iteration,count=count,sourceOpens=opened,thumbs=generated,**data)
            if not old:
                assert not opened and not generated
                assert not w.js('return !!query(".project-summary")')
                w.button('展开时间线')
                w.see('.project-summary canvas')
                w.wait('query(".fm-card.is-current img")?.naturalWidth>0')
                assert thumbs()==1 and watch.opened()==1
                w.button('收起时间线')
                w.gone('.project-summary')
                if shots:w.shot('projects-grid')
            else:assert opened>0 and data['ready']==data['visible']
            w.done()
        finally:watch.close()
    until(lambda:not Path(f'/proc/{pid}/exe').exists(),timeout=15,delay=.1)
    return data


def run(d,count,cues,rounds,base):
    with Service(d) as s:
        files=[fixture(d,i,duration=3,audio=False) for i in range(count)]
        assets=load(s,files)
        for index,a in enumerate(assets):
            f=film('分镜稿 '+str(index+1))
            item(f,a,length=3000)
            for n in range(cues):
                item(f,track=2,start=n*480,length=440,textRole='subtitle',text=f'第 {n+1} 句',y=30)
            s('studio.create',dict(film=f))
        s('cache.clear')
        # The lightweight index must not conceal external edits, even when the
        # replacement has the same size, revision and modification time.
        card=s('studio.list',dict(grid=True))[0]
        file=s.root/'projects'/card['id']/'project.json'
        before=file.read_bytes()
        stat=file.stat()
        needle=card['name'].encode()
        changed=before.replace(needle,b'X'*len(needle),1)
        assert before!=changed
        file.write_bytes(changed)
        os.utime(file,ns=(stat.st_atime_ns,stat.st_mtime_ns))
        assert next(v for v in s('studio.list',dict(grid=True)) if v['id']==card['id'])['damaged']
        s('studio.open',dict(id=card['id']),fail=True)
        file.write_bytes(before)
        assert next(v for v in s('studio.list',dict(grid=True)) if v['id']==card['id'])==card
        emit(case='grid-recovery',externalChangeRejected=True,restored=True)
    cases=[(base,True),(BIN,False)] if base else [(BIN,False)]
    table={'base':[],'final':[]}
    emit(case='batch',projects=count,cuesEach=cues,rounds=rounds)
    for n in range(rounds):
        for binary,old in (cases if not n%2 else reversed(cases)):
            sample=d/(str(n)+str(old))
            sample.mkdir()
            row=scenario(sample,binary,count,old,n,n==0)
            table['base' if old else 'final'].append(row)
    for build,rows in table.items():
        if rows:
            emit(case='grid-summary',version=build,rounds=len(rows),
                **{key:statistics.median(r[key] for r in rows) for key in ('cardsMs','settledMs')})


if __name__=='__main__':
    cli=argparse.ArgumentParser()
    cli.add_argument('--baseline',type=Path)
    cli.add_argument('--count',type=int,default=6)
    cli.add_argument('--cues',type=int,default=10)
    cli.add_argument('--rounds',type=int,default=1)
    args=cli.parse_args()
    with tempfile.TemporaryDirectory(prefix='tang-grid-') as d:run(Path(d),args.count,args.cues,args.rounds,args.baseline)
