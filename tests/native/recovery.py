"""Portable projects remain usable after partial publication and external edits."""
from patterns import *
from copy import deepcopy
from concurrent.futures import ThreadPoolExecutor
import sqlite3,sys

def database(s):
    return sqlite3.connect(s.root/'.tang-workspace/index.sqlite')

def empty(s):
    with database(s) as db:
        assert db.execute("select count(*) from film_pending").fetchone()==(0,)
        assert db.execute("select count(*) from native_state where key like 'publish-film:%'").fetchone()==(0,)

def damaged(s,k):
    return next(r for r in s('studio.list') if r['id']==k).get('damaged',False)

def run():
    with Service() as s:
        a,=load(s,[fixture(s.folder,2)])
        f=film()
        item(f,a)
        f=s('studio.create',dict(film=f))
        k=f['id']
        directory=s.root/'projects'/k
        current=directory/'project.json'
        history=directory/'history'
        for fields in [dict(asset=uid()),dict(sha='a'*64),dict(offset=1800),dict(speed=-2),dict(kind='image'),dict(track=uid())]:
            changed=deepcopy(f)
            changed['items'][0].update(fields)
            s('studio.save',dict(film=changed),fail=True)
            s('studio.create',dict(film=changed,recover=True),fail=True)
        assert s('open_film',dict(id=k))==f
        with database(s) as db:
            db.execute("CREATE TRIGGER fail_save BEFORE INSERT ON film_pending BEGIN SELECT RAISE(ABORT,'mock full disk'); END")
        assert 'mock full disk' in s('studio.save',dict(film=f,checkpoint=True),fail=True)
        s('studio.archive',dict(id=k,hide=True),fail=True)
        assert not (directory/'.archived').exists()
        assert s('open_film',dict(id=k))==f and len(list(history.iterdir()))==1
        empty(s)
        with database(s) as db:db.execute("DROP TRIGGER fail_save")
        snapshot=history.with_name('recover')
        history.rename(snapshot)
        history.write_text('unrelated')
        assert '历史目录' in s('studio.save',dict(film=f),fail=True)
        assert s('open_film',dict(id=k))==f and history.read_text()=='unrelated'
        history.unlink()
        snapshot.rename(history)
        with ThreadPoolExecutor(2) as threads:
            def commit(n):
                return s.raw(dict(id=n,method='studio.save',params=dict(film=dict(f,name=f'窗口 {n}'))))
            answers=list(threads.map(commit,[1,2]))
        assert sum(r['ok'] for r in answers)==1
        f=s('open_film',dict(id=k))
        assert f['name']==('窗口 1' if answers[0]['ok'] else '窗口 2')
        assert f['revision']==2
        emit(badSources=6,failedTransactionRolledBack=True,historyConflict=True,concurrentWriters=2,commits=1)
        current.write_bytes(b'corrupt!')
        h=s('studio.history',dict(id=k))
        assert damaged(s,k) and h[0]['recovery'] and h[0]['revision']==f['revision']
        clone=s('studio.copy',dict(id=k,version=h[0]['file'],name='最新恢复'))
        assert clone['items']==f['items'] and clone['id']!=k and current.read_bytes()==b'corrupt!'
        current.write_text(encode(f))
        backup=s.folder/'backup'
        backup.mkdir()
        s('studio.archive',dict(id=k,hide=True))
        marker=directory/'.archived'
        marker_backup=marker.read_bytes()
        s('studio.save',dict(film=f),fail=True)
        marker.unlink()
        assert damaged(s,k)
        s('backup',dict(folder=backup),True,fail=True)
        marker.write_bytes(marker_backup)
        s('studio.archive',dict(id=k,hide=False))
        assert not damaged(s,k) and not marker.exists()
        external=history/'42-1.json'
        external.write_text('user file')
        first=history/h[-1]['file']
        data=first.read_bytes()
        first.unlink()
        f.update(s('studio.save',dict(film=f,checkpoint=True)))
        assert not first.exists()
        s('backup',dict(folder=backup),True,fail=True)
        first.write_bytes(data+b' changed')
        for i in range(41):
            f['note']=str(i)
            f.update(s('studio.save',dict(film=f,checkpoint=True)))
        assert first.read_bytes()==data+b' changed' and external.read_text()=='user file'
        assert len(s('studio.history',dict(id=k)))==40
        empty(s)
        emit(archiveMarkerGuard=True,backupBlockedOnMissingHistory=True,recoveredLatest=True,keptExternalHistory=2)

def faults():
    from crash import crash,restart
    for stage in ('film-save','film-archive','film-unarchive','external-edit'):
        hook={'external-edit':'film-save','film-unarchive':'film-archive'}.get(stage,stage)
        with Service() as s:
            f=s('studio.create',dict(film=film()))
            other=s('studio.create',dict(film=film('不相关工程')))
            k=f['id']
            current=s.root/'projects'/k/'project.json'
            marker=current.with_name('.archived')
            if stage=='film-unarchive':s('studio.archive',dict(id=k,hide=True))
            s('shutdown')
            s.process.wait(10)
            s.kill()
            s.env['TANG_TEST_FAILURE']=hook
            s.start()
            saved=current.read_bytes()
            changed=dict(f,note='刚编辑的注释')
            try:
                if hook=='film-save':s('studio.save',dict(film=changed))
                else:s('studio.archive',dict(id=k,hide=stage=='film-archive'))
            except (OSError,RuntimeError):pass
            crash(s,stage)
            if stage=='external-edit':
                external=encode(dict(f,note='外部改动'))
                current.write_text(external)
            restart(s)
            assert s('open_film',dict(id=other['id']))==other
            if stage=='external-edit':
                assert damaged(s,k) and current.read_text()==external
                h=s('studio.history',dict(id=k))[0]
                assert h['recovery']
                other=s('studio.copy',dict(id=k,name='恢复另存',version=h['file']))
                assert other['note']==changed['note'] and current.read_text()==external
                current.write_bytes(saved)
                assert s('studio.save',dict(film=changed))['revision']==2
            assert not damaged(s,k)
            if hook=='film-save':
                result=s('open_film',dict(id=k))
                assert result['note']==changed['note'] and result['revision']==2
                s('studio.save',dict(film=changed),fail=True)
            else:
                assert marker.exists()==(stage=='film-archive')
            empty(s)
            emit(boundary=stage,recovered=True)

if __name__=='__main__':
    if '--faults' in sys.argv:faults()
    else:run()
