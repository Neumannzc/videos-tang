"""Cache accounting, crash residue and deletion guards on actual workspaces."""
from catalog import *
from uuid import uuid4


def stages():
    with Service() as s:
        cache=s.root/'.tang-workspace/cache'
        dest=s.root/'exports'
        other=s.folder/'outside'
        other.mkdir()
        key=s.info['workspace']
        def stage(parent, token=key, register=True):
            path=parent/('.tang-stage-'+uuid4().hex)
            path.mkdir()
            (path/'mine').write_bytes(b'partial')
            if register:
                (path/'.tang-attempt').write_text(encode(dict(workspace=token,entry=path.name,inode=path.stat().st_ino)))
            return path
        a=stage(dest)
        b=stage(dest,uuid4().hex)
        c=stage(dest,register=False)
        d=stage(dest)
        origin=dest/(d.name+'-moved')
        d.rename(origin)
        shutil.copytree(origin,d)
        e=stage(other)
        (dest/('.tang-stage-'+uuid4().hex)).symlink_to(e)
        sample=cache/'review'/'nested'/'file'
        sample.parent.mkdir(parents=True)
        sample.write_bytes(bytes(8192))
        (sample.parent/'link').symlink_to(other)
        assert s('storage.usage')['cache']==8192
        s('shutdown')
        s.process.wait(timeout=8)
        s.kill()
        s.start()
        assert not a.exists()
        for p in [b,c,d,e,origin]:
            assert (p/'mine').read_bytes()==b'partial'
        s('cache.clear')
        assert not sample.exists() and (e/'mine').exists()
        assert s('storage.usage')['cache']==0
        emit(recursive=8192,linkedExternalIgnored=True,replacedPreserved=True,unmarkedPreserved=True,cleaned=1)


def forget():
    with Service() as s:
        a,b=load(s,[fixture(s.folder,i) for i in [1,2]])
        args=dict(id=a['id'],op='forget')
        s('asset',args,fail=True)
        f=film('受保护的历史记录',640,360)
        item(f,a,0,500)
        key=s('studio.create',dict(film=f))['id']
        edit=s('studio.open',dict(id=key))
        edit['items']=[]
        item(edit,b,0,500)
        s('studio.save',dict(film=edit,checkpoint=True))
        outside=s.folder/'moved.mp4'
        path(s,a).rename(outside)
        scan(s)
        assert '历史' in s('asset',args,fail=True)
        target=s.folder/'backup'
        target.mkdir()
        s('backup',dict(folder=target),True,fail=True)
        assert list(target.iterdir())==[]
        x,=load(s,[fixture(s.folder,4)])
        path(s,x).rename(s.folder/'free.mp4')
        scan(s)
        s('asset',dict(id=x['id'],op='forget'))
        assert a['id'] in media(s) and x['id'] not in media(s)
        assert sha(outside)==a['sha']
        emit(referencedBlocked=True,invalidBackupBlocked=True,unreferencedRemoved=True)


if __name__=='__main__':
    stages()
    forget()
