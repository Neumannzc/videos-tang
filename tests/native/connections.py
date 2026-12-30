"""Local CLI, serialization, daemon lifetime, and replaced volume isolation."""
from patterns import *
import sqlite3,shutil,stat
from concurrent.futures import ThreadPoolExecutor

def clients():
    with tempfile.TemporaryDirectory(prefix='tang-cli-',dir='/tmp') as d:
        home=Path(d)
        root=home/'影片工程'
        env={**isolated(home),'TANG_IDLE_SECONDS':'3','PATH':'/usr/bin:/bin'}
        env.pop('LD_LIBRARY_PATH',None)
        cli=[BIN/'tang-video-cli']
        def call(*args,flags=None,payload=None,ok=True):
            proc=subprocess.run(cli+(flags if flags!=None else ['-w',root])+list(args),env=env,input=payload,stdout=subprocess.PIPE,stderr=subprocess.PIPE,timeout=45)
            assert (proc.returncode==0)==ok,(args,proc.stderr.decode()[:240],proc.stdout[:320])
            return json.loads(proc.stdout)['result'] if ok else (proc.stdout+proc.stderr).decode()
        call('info',ok=False)
        assert not root.exists()
        with ThreadPoolExecutor(5) as pool:
            answers=list(pool.map(lambda _:call('--init','info'),range(5)))
            assert len({v['pid'] for v in answers})==1
        engine=answers[0]['pid'];ident=answers[0]['workspace']
        assert answers[0]['schema']==4 and answers[0]['engine']=='rust'
        assert not any(lib in Path(f'/proc/{engine}/maps').read_text() for lib in ('libgtk','libwebkit','libnode','libonnxruntime','libavcodec','libEGL'))
        sock=next((home/'run').rglob('*.sock'))
        assert stat.S_IMODE(sock.stat().st_mode)==0o600
        assert len(call('methods',flags=['--connect',sock]))==29
        assert call('info',flags=['--connect',sock])['pid']==engine
        assert call('library_search','-',payload=b'{}')==[]
        data=encode(dict(method="info",id=1))+'\n{no\n'+encode(dict(method="info",id=2))+'\n'
        result=checked(cli+['-w',root,'serve'],input=data.encode(),env=env)
        lines=list(map(json.loads,result.splitlines()))
        assert lines[0]['event']=='ready' and lines[0]['data']['pid']==engine
        assert [v['ok'] for v in lines[1:]]==[True,False,True] and lines[-1]['id']==2
        file=fixture(home,8)
        args=['--async','--operation','import-one','import_assets',encode(dict(files=[file]))]
        first=call(*args)
        assert call(*args)==first
        status=until(lambda:call('task_status'),lambda rows:rows[0]['state']=='done')
        assert len(status)==1 and len(call('library_search'))==1
        call('--operation','import-one','import_assets',encode(dict(files=[fixture(home,7)])),ok=False)
        j=call('--async','create_video',encode(dict(ids=[status[0]['asset']],count=1,seconds=1,vision=False,resolution=540,device='cpu')))
        assert call('production_status',encode(dict(id=j['id'])))['state']=='review'
        assert call('events',encode(dict(after=answers[0]['sequence'])))['events']
        until(lambda:not Path(f'/proc/{engine}/exe').exists(),timeout=10,delay=.15)
        reopened=call('info')
        assert reopened['pid']!=engine and reopened['workspace']==ident
        assert call('list_productions')[0]['id']==j['id']
        assert call('events',encode(dict(after=answers[0]['sequence'])))['reset']
        call('shutdown')
        emit(connected=5,singleWriter=True,pipe=True,idempotent=True,commands=29,noDesktop=True,daemonIdle=3,restored=True)
def long_runtime():
    with tempfile.TemporaryDirectory(prefix='tang-path-',dir='/tmp') as d:
        home=Path(d)/('目录'*20)
        env=isolated(home)
        root=home/'workspace'
        cli=[BIN/'tang-video-cli','-w',root]
        start=json.loads(checked([*cli,'--init','info'],env=env))['result']
        try:
            sock=Path('/tmp')/f'tang-{os.geteuid()}'/(hashlib.sha256(bytes(root.resolve())).hexdigest()[:28]+'.sock')
            assert sock.is_socket() and stat.S_IMODE(sock.parent.stat().st_mode)==0o700
            assert json.loads(checked([*cli,'info'],env=env))['result']['pid']==start['pid']
        finally:
            checked([*cli,'shutdown'],env=env)
        until(lambda:not sock.exists(),timeout=10)
        emit(longRuntimePath=True,privateFallback=True)
def volume():
    with Service() as s:
        key=s.info['workspace']
        data=s.root/'.tang-workspace'
        cmd=[BIN/'tangd','-w',s.root,'--socket',s.folder/'run/second.sock']
        def fails(*flags):
            proc=subprocess.run([*cmd,*flags],env=s.env,stdout=subprocess.PIPE,stderr=subprocess.PIPE,timeout=8)
            assert proc.returncode!=0 and not proc.stdout
            return proc.stderr.decode()
        assert '占用' in fails()
        s('info',workspace='d'*32,fail=True)
        s('library_search',{'session':'a'*32},fail=True)
        assert not s.raw(dict(id=1,method='info',spoof=True))['ok']
        seq=s('info')['sequence']
        a,=load(s,[fixture(s.folder)])
        for k in range(270):s("asset",dict(id=a['id'],op='favorite'))
        events=s("events",dict(after=seq))
        assert events['reset'] and len(events['events'])==256
        assert s('events',dict(after=events['sequence']))['events']==[]
        for target in [data/'owner.json',data/'engine.lock',data/'index.sqlite',s.root/'projects',s.root/'videos-materials',s.root]:
            old=target.rename(target.with_name(target.name+'.offline'))
            if old.is_dir():target.mkdir()
            else:shutil.copyfile(old,target)
            try:
                assert '未连接' in s('project',dict(op='create',name='不应出现'),fail=True)
                s('snapshot',fail=True)
                if target.is_dir():assert not list(target.iterdir())
            finally:
                if target.is_dir():target.rmdir()
                else:target.unlink()
                old.rename(target)
            assert s('info')['workspace']==key
        assert not s('snapshot')['lib']['projects']
        offline=s.root.rename(s.folder/'移走的工作区')
        s('shutdown',dict(interrupt=True));s.process.wait(timeout=10);s.kill()
        assert not s.root.exists()
        offline.rename(s.root)
        assert '身份' in fails('--expected','e'*32)
        second=s.root/'person-materials';temporary=second.rename(s.folder/'原目录')
        fails('--init')
        assert not second.exists()
        temporary.rename(second)
        s.start()
        assert s('info')['workspace']==key
        emit(eventsReset=True,substitutions=6,offVolumeShutdown=True,wrongWorkspaceBlocked=True,lock=True)
def duplicate():
    with Service() as s:
        a,=load(s,[fixture(s.folder,3,duration=3)])
        spec=dict(ids=[a['id']],count=1,seconds=2,vision=False,resolution=540)
        def submit(i):return s.raw(dict(method='create_video',params=spec,id=i,operation='repeat'))
        with ThreadPoolExecutor(7) as pool:
            rr=list(pool.map(submit,range(7)))
        assert any(r['ok'] for r in rr)
        assert all(r['ok'] or '提交' in r['error'] or '执行' in r['error'] for r in rr),rr
        v=s.production(s('create_video',spec,operation='repeat')['id'])
        assert len(s('list_productions'))==1
        prev=Path(v['previewPath']);raw=prev.read_bytes()
        before=prev.stat()
        prev.write_bytes(bytes(len(raw)))
        os.utime(prev,ns=(before.st_atime_ns,before.st_mtime_ns))
        args=dict(action='approve',id=v['id'],revision=v['revision'])
        s('control_video',args,fail=True)
        prev.write_bytes(raw)
        def approve(i):return s.raw(dict(method='control_video',params=args,id=i,operation='same-approval'))
        with ThreadPoolExecutor(7) as pool:rr=list(pool.map(approve,range(7)))
        done=s.production(v['id'],'done')
        assert len(list((s.root/'exports').glob('*.sources.json')))==1
        assert Path(done['outputPath']).is_file()
        assert len({r['result']['id'] for r in rr if r['ok']})==1
        s('control_video',args,operation='same-approval')
        s('control_video',args,fail=True)
        s('control_video',dict(action='retry',id=v['id']),fail=True)
        assert len(list((s.root/'exports').glob('*.mp4')))==1
        emit(writers=7,created=1,approvals=7,delivered=1,reviewHashVerified=True)
if __name__=='__main__':
    clients()
    long_runtime()
    volume()
    duplicate()
