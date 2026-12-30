"""Kill exactly at durable boundaries. Requires the test-only tangd build."""
import sqlite3,signal
from patterns import *

def crash(s,stage):
    assert s.process.wait(30)==-signal.SIGKILL,stage
    s.kill()
def database(s):
    return sqlite3.connect(s.root/'.tang-workspace/index.sqlite')
def restart(s):
    s.env.pop('TANG_TEST_FAILURE',None)
    s.start()
    assert not list(s.root.rglob('.tang-stage-*'))
def check(stage,collision=False):
    with Service(extras={'TANG_TEST_FAILURE':stage}) as s:
        a,=load(s,[fixture(s.folder,2,duration=3)])
        if stage=='rough-cut':
            f=film()
            item(f,a,length=1000)
            try:s('create_rough_cut',dict(film=f),operation='replay')
            except (OSError,RuntimeError):pass
            crash(s,stage)
            restart(s)
            x=s('create_rough_cut',dict(film=f),operation='replay')
            assert x['revision']==1 and s('open_film',{'id':x['id']})==x
            assert len(list(s.root.glob('projects/*/project.json')))==1
            emit(boundary=stage,films=1,replayed=True)
            return
        opts=dict(name='恢复验收',ids=[a['id']],requiredIds=[a['id']],firstAsset=a['id'],
            seconds=1.6,ratio='16:9',device='cpu',resolution=540,count=1,delivery='export')
        try:s('create_video',opts,operation='start-once')
        except (OSError,RuntimeError):pass
        crash(s,stage)
        with database(s) as db:
            productions=db.execute('select id from productions').fetchall()
            assert len(productions)==1
            ident=productions[0][0]
            row=db.execute('select data, ready from production_artifacts where production=?',(ident,)).fetchone()
            if row:
                assert row[1]==0
                receipt=json.loads(row[0])['artifact']
                output=s.root/receipt['relative']
                sheet=s.root/receipt['manifest']
                assert not sheet.exists()
                if stage=='receipt':assert not output.exists()
                else:assert sha(output)==receipt['hash']
                if collision:sheet.write_bytes(b'unrelated file')
        restart(s)
        assert s.production(ident,'interrupted')['attempts']==1
        first=s('create_video',opts,operation='start-once')
        assert first['id']==ident
        s('create_video',dict(opts,seconds=2),operation='start-once',fail=True)
        ticket=dict(id=ident,action='resume')
        s('control_video',ticket,operation='resume-once')
        if collision:
            error=s.production(ident,'failed')['error']
            assert sheet.read_bytes()==b'unrelated file' and '来源表' in error
            assert sha(output)==receipt['hash']
            sheet.rename(sheet.with_suffix('.conflict'))
            s('control_video',ticket,operation='resume-twice')
        p=s.production(ident,'done')
        result=s('control_video',ticket,True,operation='resume-once')
        assert result['output']==p['output']
        mp4=list(s.root.glob('exports/*.mp4'))
        side=list(s.root.glob('exports/*.sources.json'))
        projects=list(s.root.glob('projects/*/project.json'))
        assert len(mp4)==len(side)==len(projects)==1,(mp4,side,projects)
        if stage in ['published','manifest']:
            assert p['output']['id']==receipt['id'] and p['exportStep']['reused']
        assert sha(mp4[0])==json.loads(side[0].read_text())['sha256']==p['output']['hash']
        ff('-xerror','-i',mp4[0],'-f','null','-')
        with database(s) as db:
            assert db.execute("select count(*) from production_artifacts where ready=1").fetchone()==(1,)
            assert db.execute("pragma integrity_check").fetchone()==('ok',)
        emit(boundary=stage,collision=collision,projects=len(projects),videos=len(mp4),manifests=len(side),verified=True,
            reused=bool(p['exportStep'].get('reused')),attempts=p['attempts'])
if __name__=='__main__':
    assert b'TANG_TEST_FAILURE' in (BIN/'tangd').read_bytes(),'Use the isolated fault-injection test executable.'
    for stage in ('analysis','draft','receipt','published','manifest','rough-cut'):
        check(stage)
    check('manifest',True)
