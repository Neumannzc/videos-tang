"""Offline process mapping groups for diagnosing WebKit baseline cost."""
from desktop_bench import *
import re
def report(w,daemon):
    procs=set()
    def collect(pid):
        if pid in procs:return
        procs.add(pid)
        for f in Path('/proc',str(pid),'task').glob('*/children'):
            try:
                for item in f.read_text().split():collect(int(item))
            except OSError:pass
    collect(w.proc.pid)
    collect(daemon)
    for pid in sorted(procs-{w.proc.pid}):
        path=Path('/proc')/str(pid)
        try:
            label=(path/'comm').read_text().strip()
            roll={k[:-1]:round(int(v)/1024,2) for k,v,*_ in (t.split() for t in (path/'smaps_rollup').read_text().splitlines()) if k.startswith('Pss')}
            data=(path/'smaps').read_text().splitlines()
        except OSError:continue
        name=''
        acc=Counter()
        for line in data:
            if re.match(r'[a-f0-9]+-',line):
                v=line.split(None,5)
                name=Path(v[5]).name if len(v)>5 and v[5].startswith('/usr/') else 'heap/misc'
            elif line.startswith('Pss:'):acc[name]+=int(line.split()[1])
        emit(process=label,**roll,groups={k:round(v/1024,1) for k,v in acc.most_common(12)})
def measure(extra):
    with tempfile.TemporaryDirectory(dir='/tmp',prefix='tang-idle-map-') as d:
        d=Path(d)
        with Service(d) as s: s('import_assets',dict(files=[fixture(d,0,640,360,3)]),True)
        with Browser(d,s.root,environment=extra) as w:
            w.wait('!!document.querySelector("[data-app=library]:enabled")')
            daemon=w.api('video.info')['pid']
            time.sleep(1.2)
            emit(step='idle',options=extra,**memory(w,daemon))
            report(w,daemon)
            w.quit_ui()
        checked([BIN/'tang-video-cli','-w',s.root,'shutdown'],env=w.env)
        until(lambda:not Path(f'/proc/{daemon}/exe').exists(),timeout=6)
if __name__=='__main__':
    for a in sys.argv[1:] or ['{}']:measure(json.loads(a))
