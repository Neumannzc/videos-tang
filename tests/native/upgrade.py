"""Import synthetic format-2 and format-3 workspaces without a legacy app.

The fixture was generated with the format-3 CLI using fixture(home,1) and two
one-second CPU jobs (export and review). It contains no application binaries.
"""
import tarfile
from patterns import *
import sqlite3
from contextlib import closing

def legacy_fixture(src,version=3):
    archive=Path(__file__).parent/'fixtures/format3.tar.gz'
    assert sha(archive)=='6853d7ceadfe2664ea7e5c2aac4d41d32aac67a26c153b99832936ccd2f5ea11'
    with tarfile.open(archive,'r:gz') as sample:
        assert all(p.isfile() or p.isdir() for p in sample)
        sample.extractall(src,filter='data')
    dbfile=src/'.tang-workspace/index.sqlite'
    if version==2:
        # 0.9.3 has seven catalog tables and three asset indexes. It predates
        # both the shot index and productions. Changing user_version alone
        # would not exercise the missing-table migration.
        with closing(sqlite3.connect(dbfile)) as db, db:
            db.executescript("""
                DROP TRIGGER IF EXISTS invalidate_shots;
                DROP TABLE production_artifacts;
                DROP TABLE productions;
                DROP TABLE shots;
                DROP TABLE shot_sets;
                UPDATE info SET value='0.9.3' WHERE key='appVersion';
                PRAGMA user_version=2;
            """)
            assert {r[0] for r in db.execute("SELECT name FROM sqlite_schema WHERE type='table'")}=={
                'info','assets','projects','uses','jobs','insights','film_catalog'}
    return dbfile

def inventory_of(src):
    return {p.relative_to(src):[sha(p),p.stat().st_mtime_ns] for p in src.rglob('*') if p.is_file()}

def check_format2(src,dest,cli,home):
    index=legacy_fixture(src,2)
    with closing(sqlite3.connect(index)) as db, db:
        source=db.execute("SELECT value FROM info WHERE key='id'").fetchone()[0]
        asset=json.loads(db.execute('SELECT data FROM assets LIMIT 1').fetchone()[0])
        film,history=db.execute('SELECT id,history FROM film_catalog LIMIT 1').fetchone()
        project=uid()
        db.execute("INSERT INTO projects VALUES(?,?)",(project,'旧项目'))
        db.execute('INSERT INTO uses VALUES(?,?)',(project,asset['id']))
        db.execute("UPDATE assets SET data=json_set(data,'$.favorite',json('true'),'$.note','格式 2')")
        db.execute("UPDATE insights SET data=json_set(data,'$.subtitles',json(?))",(encode([dict(start=10,end=520,text='旧版字幕')]),))
        db.execute("UPDATE jobs SET data=json_set(data,'$.state','running')")
    before=inventory_of(src)
    for args in [('info',),('--init','info')]:
        error=cli(*args,fail=True)
        assert '格式 2' in error and 'upgrade_copy' in error,error
        assert inventory_of(src)==before
    wal=index.with_suffix('.sqlite-wal')
    wal.write_bytes(b'busy')
    assert '事务' in cli('upgrade_copy',dest,fail=True)
    wal.unlink()
    media=src/asset['file']
    moved=media.rename(home/'offline')
    cli('upgrade_copy',dest,fail=True)
    moved.rename(media)
    assert not list(dest.iterdir()) and inventory_of(src)==before
    result=cli('upgrade_copy',dest)
    report=json.loads(Path(result['report']).read_text())
    assert report['from']==result['from']==2 and report['to']==result['to']==4
    assert report['sourceWorkspace']==source!=report['workspace']==result['workspace']
    assert result['stats']['assets']==1 and result['stats']['films']==2 and result['stats']['subtitles']==1
    assert result['stats']['projects']==1 and result['stats']['productions']==0 and result['stats']['chats']==0
    root=Path(result['path'])
    assert sha(root/asset['file'])==sha(media) and not media.samefile(root/asset['file'])
    backup,=(root/'.tang-workspace/backups').glob('before-native-*.sqlite')
    with closing(sqlite3.connect(backup)) as db:
        assert db.execute('PRAGMA user_version').fetchone()==(2,)
        assert db.execute('PRAGMA integrity_check').fetchone()==('ok',)
        assert db.execute("SELECT value FROM info WHERE key='id'").fetchone()==(source,)
    with Service(home,name=root,init=False) as s:
        lib=s('snapshot')['lib']
        assert lib['assets'][0]['favorite'] and lib['assets'][0]['note']=='格式 2'
        assert lib['projects'][0]['assets']==[asset['id']]
        assert s('studio.insight',dict(id=asset['id']))['subtitles'][0]['text']=='旧版字幕'
        assert len(s('studio.history',dict(id=film)))==len(json.loads(history))
        assert all(j['archivedSource'] and j['state']=='cancelled' for j in lib['jobs'])
        assert '只读' in s('retry_task',dict(id=lib['jobs'][0]['id']),fail=True)
    assert inventory_of(src)==before
    current=inventory_of(root)
    assert '无需再次导入' in cli('upgrade_copy',dest,workspace=root,fail=True)
    assert inventory_of(root)==current
    # A future/unsupported version or a partial database must never be
    # relabelled as a healthy blank library.
    for version in [1,5]:
        with closing(sqlite3.connect(index)) as db:
            db.execute(f'PRAGMA user_version={version}')
        unchanged=inventory_of(src)
        assert f'格式 {version}' in cli('info',fail=True)
        assert f'格式 {version}' in cli('upgrade_copy',dest,fail=True)
        assert inventory_of(src)==unchanged
    with closing(sqlite3.connect(index)) as db:
        db.executescript('PRAGMA user_version=2; DROP TABLE uses;')
    unchanged=inventory_of(src)
    assert '索引不完整' in cli('upgrade_copy',dest,fail=True)
    assert inventory_of(src)==unchanged and list(dest.iterdir())==[root]
    for invalid in [b'too short',b'x'*60+b'\0\0\0\x02']:
        index.write_bytes(invalid)
        unchanged=inventory_of(src)
        assert '索引' in cli('info',fail=True)
        assert '索引' in cli('upgrade_copy',dest,fail=True)
        assert inventory_of(src)==unchanged and list(dest.iterdir())==[root]
    emit(format2=report['stats'],preserved=len(before),backup=True,refusals=14)

def run():
    with tempfile.TemporaryDirectory(prefix='tang-upgrade-') as d:
        home=Path(d)
        env=isolated(home)
        def cli(*args,workspace=None,fail=False):
            p=subprocess.run([BIN/'tang-video-cli','-w',workspace or src,*args],env=env,capture_output=True,timeout=90)
            assert bool(p.returncode)==fail,(args,p.returncode,p.stderr[-500:].decode(),p.stdout[:800].decode(errors="replace"))
            v=json.loads(p.stdout)
            assert v['ok']!=fail
            return v.get('error',v.get('result'))
        src=home/'格式 2'
        dest=home/'副本 2'
        dest.mkdir()
        check_format2(src,dest,cli,home)
        src=home/'格式 3'
        dest=home/'副本 3'
        dest.mkdir()
        dbfile=legacy_fixture(src)
        data=src/'.tang-workspace'
        db=sqlite3.connect(dbfile)
        db.execute("PRAGMA foreign_keys=ON")
        source,=db.execute("select value from info where key='id'").fetchone()
        tasks=[json.loads(row[0]) for row in db.execute('select data from productions')]
        task,=[v for v in tasks if v['state']=='done']
        active,=[v for v in tasks if v['state']=='review']
        with db:
            asset=json.loads(db.execute('select data from assets limit 1').fetchone()[0])
            db.execute("update assets set data=json_set(data,'$.futureTag','旧资料')")
            db.execute("update insights set data=json_set(data,'$.subtitles',json(?))",(encode([dict(start=25,end=750,text='旧字幕')]),))
            job=db.execute("select id from jobs limit 1").fetchone()[0]
            db.execute("update jobs set data=json_set(data,'$.state','running') where id=?",(job,))
            db.execute("update productions set data=json_set(data,'$.approved',1) where id=?",(active['id'],))
            _,revision,hist=db.execute("select id, revision, history from film_catalog where id=?",(task['film'],)).fetchone()
        db.close()
        chats=home/'data/tang-video/pi/sessions'/source
        chats.mkdir(parents=True)
        talk=uid()
        info=dict(id=talk,title='只读演练',workspace=source,updated=100,model='legacy',profile='legacy')
        msgs=[dict(role='user',text='原来的消息'),dict(role='tool',text='搜索',tool='bili_search',results=[dict(title='旧结果',bvid='BV0000000001',page=2)])]
        (chats/(talk+'.json')).write_text(encode(dict(info=info,messages=msgs,approval='FORBIDDEN',context='SECRET')))
        (chats/(uid()+'.json')).write_text('broken')
        def inventory():
            return inventory_of(src)
        before=inventory()
        assert 'upgrade_copy' in cli('--init','info',fail=True)
        assert inventory()==before
        for bad in ['owner.json','index.sqlite-wal','index.sqlite-journal']:
            path=data/bad
            path.write_bytes(b'busy')
            cli('upgrade_copy',dest,fail=True)
            path.unlink()
        cli('upgrade_copy',data,fail=True)
        link=src/'videos-materials/out'
        link.symlink_to(home)
        cli('upgrade_copy',dest,fail=True)
        link.unlink()
        for path in [src/asset['file'],next((src/'exports').glob('*.sources.json')),src/'projects'/task['film']/'project.json']:
            stat=path.stat()
            content=path.read_bytes()
            path.write_bytes(b'z'*len(content))
            os.utime(path,ns=(stat.st_atime_ns,stat.st_mtime_ns))
            failed=cli('upgrade_copy',dest,fail=True)
            assert not list(dest.iterdir()),failed
            assert path.read_bytes()==b'z'*len(content)
            path.write_bytes(content)
            os.utime(path,ns=(stat.st_atime_ns,stat.st_mtime_ns))
        result=cli('upgrade_copy',dest,'--with-chat')
        assert inventory()==before
        report=json.loads(Path(result['report']).read_text())
        assert report['from']==3 and report['to']==4 and report['sourceWorkspace']==source and report['workspace']!=source
        assert result['stats']['subtitles']==1 and result['stats']['exports']==1 and result['stats']['chats']==1,report
        assert any('futureTag' in s for s in report['issues']) and any('会话' in s for s in report['issues'])
        assert not any('SECRET' in s for s in report['issues'])
        with Service(home,name=result['path'],init=False) as s:
            assert s('snapshot')['lib']['assets'][0]['futureTag']=='旧资料'
            assert s('production_status',dict(id=active['id']))['state']=='cancelled'
            assert s('production_status',dict(id=task['id']))['state']=='done'
            assert '归档' in s('control_video',dict(id=active['id'],action='resume'),fail=True)
            assert '只读' in s('retry_task',dict(id=job),fail=True)
            s('agent.select',dict(id=talk,op='open'))
            state=s('agent.state')
            assert '原来的消息' in encode(state) and '旧结果' in encode(state) and 'SECRET' not in encode(state) and 'FORBIDDEN' not in encode(state)
            assert '只读' in s('agent.send',dict(text='继续'),fail=True)
            assert '只读' in s('agent.collect',dict(index=1,numbers=[0]),fail=True)
            assert s('studio.insight',dict(id=asset['id']))['subtitles'][0]['text']=='旧字幕'
            history=s('studio.history',dict(id=task['film']))
            assert len(history)==len(json.loads(hist))
            output=s('export_film',dict(id=task['film'],revision=revision,settings=dict(device='cpu')),True)
            assert frames(output['path'])[0]['nb_read_frames']=='30'
        assert inventory()==before
        other=cli('upgrade_copy',dest)
        assert other['stats']['chats']==0 and other['workspace']!=result['workspace']
        emit(upgrade=report['stats'],warnings=report['issues'],unchanged=len(before),refusals=9,reExport=30)
if __name__=='__main__':run()
