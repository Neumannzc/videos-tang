"""Deterministic interruptions at file-publication boundaries. Use the test engine."""
from catalog import *
from crash import crash,database,restart
from concurrent.futures import FIRST_COMPLETED, ThreadPoolExecutor, wait
from threading import Barrier

def gate(s,name):
    marker=s.folder/'tmp'/('tang-gate-'+name)
    until(lambda:marker.exists(),timeout=12,delay=.015)
    return marker
def stopped(s):
    s('shutdown',dict(interrupt=True))
    assert s.process.wait(timeout=10)==0
    s.kill()

def publishing():
    # The test engine pauses after the catalog commits and before portable
    # project files are updated. Readers must not report a damaged project.
    for stage in ('film-save','film-archive'):
        with Service(extras={'TANG_TEST_HOLD':stage}) as s, ThreadPoolExecutor(5) as pool:
            f=s('studio.create',dict(film=film('并发读取')))
            key=f['id']
            current=s.root/'projects'/key/'project.json'
            archived=stage=='film-archive'
            change={**f,'name':'保存后的工程'}
            if archived:writer=pool.submit(s,'studio.archive',dict(id=key,hide=True))
            else:writer=pool.submit(s,'studio.save',dict(film=change))
            marker=gate(s,stage)
            ready=Barrier(5,timeout=5)
            def read(method,params):
                ready.wait()
                return s(method,params)
            try:
                with database(s) as db:
                    assert db.execute('SELECT id FROM film_pending').fetchall()==[(key,)]
                assert json.loads(current.read_text())==f
                readers=[pool.submit(read,method,args) for method,args in [
                    ('studio.open',dict(id=key)),('studio.list',{}),
                    ('studio.list',dict(grid=True)),('studio.history',dict(id=key))]]
                ready.wait()
                # The daemon still serves unrelated requests while these wait.
                assert s('info')['pid']==s.process.pid
                done,_=wait(readers,timeout=.2,return_when=FIRST_COMPLETED)
                assert not done,'A project read escaped before file publication'
            finally:
                marker.unlink()
            result=writer.result(10)
            expected=f if archived else {**change,**result}
            opened,full,grid,history=[x.result(10) for x in readers]
            assert opened==expected==json.loads(current.read_text())
            assert full==grid and len(full)==1
            assert full[0]['revision']==expected['revision'] and full[0]['archived']==archived
            assert not full[0].get('damaged') and full[0]['name']==expected['name']
            assert history and not any(v.get('recovery') for v in history)
            if not archived:
                # A real publication failure must still alert the user and
                # preserve a conflicting file. Release the write guard too.
                pending={**expected,'name':'写入被打断'}
                writer=pool.submit(s.raw,dict(method='studio.save',params=dict(film=pending)))
                marker=gate(s,stage)
                try:
                    current.write_text('unrelated')
                finally:
                    marker.unlink()
                assert not writer.result(10)['ok']
                assert '待恢复' in s('studio.open',dict(id=key),fail=True)
                assert s('studio.list',dict(grid=True))[0]['damaged']
                assert s('studio.history',dict(id=key))[0]['recovery']
                assert current.read_text()=='unrelated'
    emit(publication=True,saveAndArchive=True,concurrentReads=8,partialReads=0,failedWriteReported=True)

def reconnect():
    with Service(extras={'TANG_TEST_HOLD':'reconnect'}) as s, ThreadPoolExecutor(2) as pool:
        src=fixture(s.folder)
        digest=sha(src)
        a,=load(s,[src])
        k=a['id']
        intended=path(s,a)
        intended.unlink()
        assert scan(s)['offline']==1
        def begin():
            return pool.submit(s.raw,dict(method='reconnect',params=dict(id=k,file=src))),gate(s,'reconnect')
        answer,marker=begin()
        assert s('info')['busy']
        s('import_assets',dict(files=[src]),fail=True)
        s('shutdown',fail=True)
        staged=next(rawdir(s).glob('.tang-stage-*/source.*'))
        staged.write_bytes(b'changed')
        marker.unlink()
        result=answer.result(10)
        assert not result['ok'] and '副本校验' in result['error']
        assert sha(src)==digest and not intended.exists() and media(s)[k]['missing']
        assert not list(rawdir(s).glob('.tang-stage-*'))
        with database(s) as db:
            db.execute("CREATE TRIGGER fail_move BEFORE INSERT ON assets BEGIN SELECT RAISE(ABORT,'mock index failure'); END")
        answer,marker=begin();marker.unlink()
        result=answer.result(10)
        assert not result['ok'] and 'mock index failure' in result['error'],result
        assert sha(src)==digest and not intended.exists()
        with database(s) as db:
            assert db.execute('select count(*) from file_intents').fetchone()[0]==0
            db.execute("DROP TRIGGER fail_move")
        answer,marker=begin()
        stopped(s)
        assert not answer.result(10)['ok'] and not intended.exists()
        assert not list(rawdir(s).glob('.tang-stage-*'))
        marker.unlink()
        s.env.pop('TANG_TEST_HOLD')
        s.start()
        intended.write_bytes(b'unrelated')
        s('reconnect',dict(id=k,file=intended),fail=True)
        assert intended.read_bytes()==b'unrelated'
        s('reconnect',dict(id=k,file=src))
        linked=path(s,media(s)[k])
        assert linked!=intended and sha(linked)==sha(src)==digest and intended.read_bytes()==b'unrelated'
        assert len(media(s))==1
        emit(reconnect=True,corruptCopyBlocked=True,rollback=True,concurrentDenied=True,
             shutdown=True,reoccupiedPreserved=True,originalPreserved=True)
def backup():
    with Service(extras={'TANG_TEST_HOLD':'backup'}) as s:
        src=fixture(s.folder)
        a,=load(s,[src])
        f=film();item(f,a)
        f=s('studio.create',dict(film=f))
        dest=s.folder/'dest';dest.mkdir()
        def begin():
            j=s('backup',dict(folder=dest))
            return j,gate(s,'backup')
        def finish(j):
            return until(lambda:s('task_status',dict(id=j['id']))[0],lambda row:row['state'] not in ('queued','running'))
        j,marker=begin()
        s('studio.save',dict(film=f,checkpoint=True),fail=True)
        s('asset',dict(id=a['id'],op='trash'),fail=True)
        s('backup',dict(folder=dest),fail=True)
        staged=next(dest.glob('.tang-stage-*'))/a['file']
        staged.write_bytes(b'bad')
        marker.unlink()
        failed=finish(j)
        assert failed['state']=='error' and '副本' in failed['message'],failed
        assert not list(dest.iterdir())
        j,marker=begin()
        s('cancel_batch',dict(batch=j['batch']))
        assert finish(j)['state']=='cancelled'
        marker.unlink()
        assert not list(dest.iterdir())
        f.update(s('studio.save',dict(film=f,checkpoint=True)))
        assert f['revision']==2 and sha(path(s,a))==sha(src)
        emit(backup=True,frozen=True,badCopyBlocked=True,cancelled=True,unfrozen=True,noPartial=True)

def move():
    with Service(extras={'TANG_TEST_FAILURE':'move-media'}) as s:
        src=fixture(s.folder)
        project=s('project',dict(op='create',name='恢复'))
        try:s('import_assets',dict(files=[src],project=project),True)
        except (OSError,RuntimeError):pass
        crash(s,'move-media')
        with database(s) as db:
            data=json.loads(db.execute('SELECT data FROM file_intents').fetchone()[0])
        assert data['asset']['sha']==sha(src)
        restart(s)
        assets=s('library_search',dict(project=project))
        assert len(assets)==1 and assets[0]['id']==data['asset']['id']
        failed=s('task_status')[0]
        assert failed['state']=='interrupted'
        again=s('retry_task',dict(id=failed['id']),True)
        assert again['asset']==assets[0]['id'] and again['state']=='existing'
        assert len(list(rawdir(s).rglob('*.mp4')))==1
        with database(s) as db:
            assert db.execute('select count(*) from file_intents').fetchone()[0]==0
        emit(moveInterrupted=True,originalId=True,project=True,duplicates=0)
if __name__=='__main__':
    reconnect()
    backup()
    move()
    publishing()
