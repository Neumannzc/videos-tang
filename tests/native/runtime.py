"""Isolated, network-free component installation, health and recovery."""
from harness import *
from uuid import uuid4
import concurrent.futures as futures
import shutil


def health(value,part):
    return next(v for v in value['health'] if v['part']==part)
def run():
    with tempfile.TemporaryDirectory(prefix="tang-runtime-") as d:
        h=Path(d)
        # Only give the test engine a standard-install resource tree.
        minimal=h/'standard'
        minimal.mkdir()
        for name in ('runtime.tangkit','parts.json','libtangdecode.so'):
            shutil.copyfile(RES/name,minimal/name)
        shutil.copytree(RES/'connectors',minimal/'connectors')
        extra=dict(TANG_RESOURCES=str(minimal))
        component=h/'data/tang-video/native/components'
        registry=component/'active.json'
        state=lambda s:s('snapshot')['env']
        with Service(h,name='one',extras=extra) as a,Service(h,name='two',extras=extra) as b:
            assert state(a)['source']=='offline' and not state(b)['bili']
            assert not state(a)['local']['voice'] and not registry.exists()
            assert not (component/'media').exists()
            a('runtime.source',dict(source='bad'),fail=True)
            a('runtime.install',dict(parts=['base'],online=True),fail=True)
            a('runtime.install',dict(parts=[]),fail=True)
            a('runtime.install',dict(parts=['node']),fail=True)
            a('bili.status',fail=True)
            a('runtime.configure',dict(action='rollback'),fail=True)
            v=a('runtime.detect')
            assert [x['state'] for x in v['health']]==['ok','ok','ok','off'],v
            with futures.ThreadPoolExecutor(2) as pool:
                left=pool.submit(a,'runtime.configure',dict(action='enable'))
                right=pool.submit(b,'runtime.source',dict(source='cn'))
                left.result()
                right.result()
            for s in [a,b]:
                assert state(s)['source']=='cn' and state(s)['bili']
            b('runtime.configure',dict(action='disable'))
            assert not state(a)['bili']
            a('runtime.configure',dict(action='rollback'))
            assert state(b)['bili']
            a('runtime.source',dict(source='official'))
            b('runtime.source',dict(source='offline'))
            invalid=h/'bad.tangkit'
            invalid.write_bytes(b'x'*500000)
            before=sha(registry)
            a('runtime.install',dict(parts=['media'],kit=invalid),fail=True)
            assert sha(registry)==before
            media=Path(health(state(a),'media')['path'])
            (media/'ffprobe').write_bytes(b'broken')
            assert health(a('runtime.detect'),'media')['state']=='error'
            v=b('runtime.install',dict(parts=['media'],kit=RES/'runtime.tangkit'))
            assert health(v,'media')['state']=='ok'
            assert health(state(a),'media')['path']==health(v,'media')['path']!=str(media)
            bad=b('runtime.configure',dict(action='rollback'),fail=True)
            assert '变化' in bad or '失败' in bad
            # A damaged external binary with unchanged mtime must not run.
            tools=h/'trusted'
            tools.mkdir()
            for exe in ['ffmpeg','ffprobe']:shutil.copy2('/usr/bin/'+exe,tools/exe)
            assert health(a('runtime.configure',dict(action='external',folder=tools)),'media')['path']==str(tools)
            stat=(tools/'ffprobe').stat()
            (tools/'ffprobe').write_bytes(b'x'*stat.st_size)
            os.utime(tools/'ffprobe',ns=(stat.st_atime_ns,stat.st_mtime_ns))
            assert health(state(b),'media')['path']==health(v,'media')['path']
            assert a('import_assets',dict(files=[fixture(h,7)]),True)[0]['state']=='done'
            b('runtime.configure',dict(action='internal'))
            emit(standard=True,dualWorkspace=True,offlineOnly=True,repaired=True,corruptRollback=bad,externalFallback=True)
            before=sha(registry)
            a('runtime.install',dict(parts=['voice']),fail=True)
            assert sha(registry)==before
            assert media.is_dir()
            unknown=component/('media-'+uuid4().hex)
            unknown.mkdir()
            (unknown/'my-file').write_bytes(b'keep')
        with Service(h,name='one',init=False,extras=extra) as s:
            assert not media.exists() and (unknown/'my-file').read_bytes()==b'keep'
            assert len(s('library_search'))==1
        registry.write_bytes(b'not JSON')
        with Service(h,name='one',init=False,extras=extra) as s:
            v=state(s)
            assert v['notice'] and v['source']=='offline' and not v['bili'] and len(s('library_search'))==1
            assert any(p.read_bytes()==b'not JSON' for p in component.glob('active-damaged-*.json'))
            s('runtime.install',dict(parts=['media']))
            assert health(state(s),'media')['state']=='ok'
            emit(quarantined=True,repairAfterBrokenRegistry=True,prunedOwnedOnly=True)

if __name__=='__main__': run()
