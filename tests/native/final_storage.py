"""Negative tests for the optional final video cache, in disposable workspaces."""
from final_reuse import Service, folder, load, film, item, subtitles, render, digest, save, out, emit, codes, sha
from pathlib import Path
import os


def scene(s,seconds=12):
    asset,=load(s,[folder()/'long.mp4'])
    f=film('复用异常检验')
    item(f,asset,length=seconds*1000)
    subtitles(f)
    return asset,s('studio.create',dict(film=f)),s.root/'.tang-workspace/cache/segments'


def part(s):
    _,f,root=scene(s)
    before=render(s,f,'before',3)
    head,=[p for p in root.glob('final-*.mp4') if codes(p)==list(range(100))]
    with head.open('r+b') as fp:
        fp.seek(head.stat().st_size//2)
        bit=fp.read(1)
        fp.seek(-1,1)
        fp.write(bytes([bit[0]^1]))
    f['items'][-1]['text']='修改另一段'
    save(s,f)
    failed=out(s,f,0,12000,reuse=True)
    assert failed['stats'].get('reuseFallback'),failed['stats']
    check=out(s,f,0,12000)
    p=failed['path']
    assert codes(p)==list(range(300))
    assert digest(p)==digest(check['path'])!=digest(before)
    assert digest(p,'a')==digest(check['path'],'a')
    render(s,f,'one-remains',3,1)
    render(s,f,'fresh-again',3,3,True)
    emit(case='damaged-segment',frames=300,fullVideoEqual=True,audioEqual=True,recovered=True)


def capacity(s):
    _,f,root=scene(s,60)
    # Estimated double copy exceeds 2 GiB at 150 Mbit/s. The actual black and
    # white input compresses well, so this never needs to fill the local disk.
    result=out(s,f,0,60000,bitrate=150,reuse=True)
    assert '缓存空间不足' in result['stats'].get('reuseFallback',''),result['stats']
    assert not list(root.glob('final-*')) and codes(result['path'])==list(range(1500))
    emit(case='cache-budget',frames=1500,rateMbps=150,seconds=60,correct=True,
        cacheFiles=0,outputBytes=Path(result['path']).stat().st_size)


def missing(s):
    _,f,root=scene(s)
    # Simulate an unusable cache directory without changing permissions.
    if root.exists():
        assert not list(root.iterdir())
        root.rename(root.with_name('segments-before'))
    with root.open('xb') as fp:fp.write(b'fixture')
    result=out(s,f,0,12000,reuse=True)
    assert result['stats'].get('reuseFallback') and codes(result['path'])==list(range(300)),result['stats']
    assert root.read_bytes()==b'fixture'
    emit(case='cache-unavailable',fallback=True,unrelatedFilePreserved=True)


def source(s):
    a,f,root=scene(s)
    render(s,f,'cached-before-source-change',3)
    src=(s.root/a['file']).resolve()
    assert src.is_relative_to(s.root) and not src.samefile(folder()/'long.mp4')
    stat=src.stat()
    assert stat.st_nlink==1 and sha(src)==a['sha']
    with src.open('r+b') as fp:
        fp.seek(-1,2)
        bit=fp.read(1)
        fp.seek(-1,2)
        fp.write(bytes([bit[0]^1]))
    os.utime(src,ns=(stat.st_atime_ns,stat.st_mtime_ns))
    error=out(s,f,0,12000,reuse=True,fail=True)
    assert '素材内容与索引不一致' in error and sha(folder()/'long.mp4')==a['sha'],error
    emit(case='source-changed',sizeUnchanged=True,mtimeUnchanged=True,exportBlocked=True)


if __name__=='__main__':
    for test in (part,capacity,missing,source):
        with Service() as s:test(s)
