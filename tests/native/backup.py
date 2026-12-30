"""Backups, portable packages, project history, and deliberately broken copies."""
from patterns import *
import sqlite3,shutil
def verify_export(s,key,revision):
    r=s("export_film",dict(id=key,revision=revision,settings=dict(device='cpu',name='独立复查')),True)
    assert r['state']=='done' and int(frames(r['path'])[0]['nb_read_frames'])==90,r
    return sha(r['path'])
def run():
    with Service() as s:
        dest=s.folder/'备份目录'
        dest.mkdir()
        a,b,trash=load(s,[fixture(s.folder,i) for i in (2,4,6)])
        project=s('project',dict(op='create',name='工作版本'))
        s('project',dict(op='add',id=project,asset=a['id']))
        s('asset',dict(op='favorite',id=b['id']))
        s('asset',dict(op='trash',id=trash['id']))
        spec=dict(ids=[a['id'],b['id']],mustUseAll=True,count=2,seconds=3,vision=False,resolution=540,device='cpu')
        r=s('create_video',spec,True,operation='create-draft')
        x=s('control_video',dict(id=r['id'],revision=r['revision'],action='approve'),True,operation='export-approved')
        assert x['state']=='done'
        key=x['film']
        f=s('studio.open',dict(id=key))
        for n in range(45):
            f['note']=f'第 {n+1} 版'
            nextRev=s('studio.save',dict(film=f,checkpoint=True))
            assert nextRev['revision']==f['revision']+1
            if n==0:s('studio.save',dict(film=f,checkpoint=True),fail=True)
            f.update(nextRev)
        history=s('studio.history',dict(id=key))
        assert len(history)==40 and len(list((s.root/'projects'/key/'history').glob('*.json')))==40,len(history)
        v=s('studio.copy',dict(id=key,name='从历史恢复',version=history[-1]['file']))
        assert v['id']!=key and v['note']!=f['note']
        s('studio.archive',dict(id=v['id'],hide=True))
        assert any(r['id']==v['id'] and r['archived'] for r in s('studio.list'))
        s('studio.archive',dict(id=v['id'],hide=False))
        assert '版本' in s('export_film',dict(id=key,revision=1),fail=True)
        s('studio.copy',dict(id=key,version='../bad.json',name='拷贝'),fail=True)
        manual=verify_export(s,key,f['revision'])
        emit(history=len(history),staleWritesBlocked=True,restoreCopy=True,archive=True)
        pack=Path(s('studio.pack',dict(id=key,folder=dest),True)['path'])
        assert len(list((pack/'media').iterdir()))==2
        full=s('backup',dict(folder=dest),True)
        saved=Path(full['path'])
        checks=json.loads((saved/'.tang-workspace/backup-checksums.json').read_text())
        assert checks['includeExports'] and full['includeExports']
        for rec in checks['files']:
            assert sha(saved/rec['file'])==rec['sha256']
        for name in ['outputPath','previewPath','manifestPath']:
            path=Path(x[name])
            assert sha(saved/path.relative_to(s.root))==sha(path)
        assert not (saved/'.tang-workspace/owner.json').exists()
        assert not list(saved.rglob('.tang-stage-*'))
        with sqlite3.connect(saved/'.tang-workspace/index.sqlite') as db:
            for table in ['jobs','operations','conversations','productions','production_artifacts','cached_steps','native_state']:
                assert db.execute(f'SELECT count(*) FROM {table}').fetchone()[0]==0,table
            assert db.execute('select count(*) from shots').fetchone()[0]>=2
            assert db.execute('pragma integrity_check').fetchone()[0]=='ok'
        with Service(s.folder/'restore',name=saved,init=False) as restored:
            assert restored.info['workspace']!=s.info['workspace']
            assert restored('studio.open',dict(id=key))==s('studio.open',dict(id=key))
            assert restored('studio.history',dict(id=key))==history
            assert len(restored('library_search',dict(project=project)))==1
            assert not restored('list_productions')
            restored('asset',dict(op='restore',id=trash['id']))
            assert len(restored('library_search'))==3
            reexport=verify_export(restored,key,f['revision'])
            assert reexport==manual
        emit(fullBackup=True,verifiedFiles=len(checks['files']),restoredWork=True,reexportIdentical=True,isolatedRuntime=True)
        manifest=Path(x['manifestPath'])
        original=manifest.read_bytes()
        manifest.write_bytes(original+b' ')
        before=set(dest.iterdir())
        assert '变化' in s('backup',dict(folder=dest),True,fail=True)
        assert before==set(dest.iterdir())
        manifest.unlink()
        assert '移走' in s('backup',dict(folder=dest),True,fail=True)
        light=Path(s('backup',dict(folder=dest,includeExports=False),True)['path'])
        assert not (light/'exports').exists()
        manifest.write_bytes(original)
        projectPath=s.root/'projects'/key/'project.json'
        original=projectPath.read_bytes()
        projectPath.write_bytes(b'{}')
        s('backup',dict(folder=dest),True,fail=True)
        projectPath.write_bytes(original)
        assert not list(dest.glob('.tang-stage-*'))
        emit(lightBackup=True,missingManifestRejected=True,changedManifestRejected=True,damagedFilmRejected=True)
        with Service(s.folder/'other') as t:
            file=pack/'film.json'
            data=json.loads(file.read_text())
            row=data['files'][1]
            path=row['file']
            row['file']='../outside.mp4'
            file.write_text(encode(data))
            t('studio.unpack',dict(folder=pack),True,fail=True)
            assert not t('library_search')
            row['file']=path
            file.write_text(encode(data))
            original=(pack/path).read_bytes()
            (pack/path).write_bytes(b'no')
            t('studio.unpack',dict(folder=pack),True,fail=True)
            assert not t('library_search')
            (pack/path).write_bytes(original)
            result=t('studio.unpack',dict(folder=pack),True)
            assert result['film']!=key and len(t('library_search'))==2
            imported=t('open_film',dict(id=result['film']))
            assert verify_export(t,result['film'],imported['revision'])==manual
            more=t('studio.unpack',dict(folder=pack),True)
            assert more['film']!=result['film'] and len(t('library_search'))==2
            emit(portable=True,sourceChecks=2,noPartialImport=True,reexportIdentical=True,reused=True)
if __name__=='__main__':run()
