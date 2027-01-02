"""Single Ubuntu installer. Optional inference components ship independently."""
import argparse,hashlib,json,os,shutil,subprocess as sp,tempfile,tomllib
from pathlib import Path
here=Path(__file__).resolve().parent
root=here.parents[1]
native=Path(os.getenv('TANG_BUILD_DIR',root/'native-dist'))
res=native/'resources'
version=tomllib.loads((root/'Cargo.toml').read_text())['workspace']['package']['version']
deps=' '.join((here/'depends.txt').read_text().split())
lock=json.loads((here/'parts.json').read_text())
binaries=('tang-video','tangd','tang-video-cli')
def sha(path,algorithm='sha256'):
    with path.open('rb') as inp:return hashlib.file_digest(inp,algorithm).hexdigest()
def write(path,text):
    path.parent.mkdir(parents=True,exist_ok=True)
    path.write_text(text);path.chmod(0o644)
def copy(src,target,executable=False):
    assert src.is_file() and not src.is_symlink(),src
    if executable or src.suffix=='.so' and src.parent.name in ('resources','gstreamer'):
        blob=src.read_bytes()
        private={root,Path.home(),Path(os.environ.get('CARGO_HOME',Path.home()/'.cargo'))}
        for folder in private:
            if folder.is_absolute() and folder!=Path('/') and os.fsencode(folder)+b'/' in blob:
                raise ValueError(f'编译产物包含本机构建路径 · {src.name}')
    target.parent.mkdir(parents=True,exist_ok=True)
    shutil.copyfile(src,target)
    target.chmod(0o755 if executable else 0o644)

def licenses():
    meta=json.loads(sp.check_output(['cargo','metadata','--format-version','1','--locked','--offline','--filter-platform','x86_64-unknown-linux-gnu'],cwd=root))
    packages=[(p,Path(p['manifest_path']).parent) for p in meta['packages'] if p['source']]
    for name in ('react','react-dom','scheduler','lucide-react'):
        d=root/'node_modules'/name
        packages.append((json.loads((d/'package.json').read_text()),d))
    rows=['棠剪 '+version+' · Ubuntu 26.04 amd64','Rust, web UI and build dependencies','']
    texts={}
    for p,folder in sorted(packages,key=lambda a:(a[0]['name'],a[0]['version'])):
        key=p['name']+' '+p['version']
        rows.append(key+'  '+(p.get('license') or p.get('license_file') or 'See project source'))
        for f in sorted(folder.iterdir()):
            if f.is_file() and f.name.lower().startswith(('license','copying','notice')) and f.stat().st_size<300000:
                text=f.read_text(errors='replace').strip()
                if text:texts.setdefault(text,[]).append(key+' / '+f.name)
    for text,where in texts.items():rows+=['','\n'.join(where),text]
    return '\n'.join(rows)+'\n'
def stage(folder,notices):
    app=folder/'opt/tang-video'
    bindir=folder/'usr/bin';bindir.mkdir(parents=True)
    for name in binaries:
        f=native/name
        assert f.read_bytes()[:4]==b'\x7fELF'
        assert not any(x in f.read_bytes() for x in (b'TANG_TEST_FAILURE',b'TANG_TEST_PLATFORM',b'network disabled during platform regression'))
        copy(f,app/name,True)
        (bindir/name).symlink_to('/opt/tang-video/'+name)
    for name in ['parts.json','runtime.tangkit','libtangdecode.so','gstreamer/libgsttangmedia.so']:
        copy(res/name,app/'resources'/name)
    for name,digest in lock['connectors'].items():
        assert Path(name).name==name and sha(res/'connectors'/name)==digest
        copy(res/'connectors'/name,app/'resources/connectors'/name)
    copy(here.parent/'tang-video.desktop',folder/'usr/share/applications/tang-video.desktop')
    copy(root/'apps/desktop/assets/icon.png',folder/'usr/share/icons/hicolor/256x256/apps/tang-video.png')
    docs=folder/'usr/share/doc/tang-video'
    write(docs/'copyright',notices+"""
FFmpeg, SDL and CPython notices are bundled in runtime.tangkit.
Platform dependencies include their own metadata and license files.
Inference is optional. See the source and license information in the separate model catalog.
""")
    copy(here.parent/'ubuntu-constraints.txt',docs/'ubuntu-constraints.txt')
    copy(here.parent/'wheels.json',docs/'wheels.json')
    if (root/'docs/原生版使用说明.md').is_file():copy(root/'docs/原生版使用说明.md',docs/'README.zh_CN.md')
    actual=0;checks=[]
    for path in sorted(folder.rglob('*')):
        if path.is_symlink():continue
        if path.is_dir():path.chmod(0o755);continue
        checks.append(f"{sha(path,'md5')}  {path.relative_to(folder)}")
        actual+=(path.stat().st_size+1023)//1024
    control=folder/'DEBIAN'
    write(control/'control',f"""Package: tang-video
Version: {version}
Architecture: amd64
Section: video
Priority: optional
Maintainer: Tang Video <local@localhost>
Installed-Size: {actual}
Depends: {deps}
Recommends: gnome-keyring
Description: Tang Video - Standard desktop workspace for Ubuntu 26.04
 Tauri desktop, local Rust engine, command-line client, isolated collection,
 background production, precise editing and verified FFmpeg deliveries.
""")
    write(control/'md5sums','\n'.join(checks)+'\n')
    folder.chmod(0o755);control.chmod(0o755)
    return actual
def main():
    if not __debug__:raise SystemExit('打包校验需要启用 Python 断言')
    p=argparse.ArgumentParser()
    p.add_argument('--output',type=Path,default=root/'.build/native/packages')
    args=p.parse_args()
    out=args.output.resolve();out.mkdir(parents=True,exist_ok=True)
    assert sha(res/'parts.json')==sha(here/'parts.json')
    assert sp.check_output([native/'tangd','--version'],text=True).strip()==version
    assert sp.check_output([native/'tang-video-cli','--version'],text=True).strip()==version
    notices=licenses()
    env=dict(os.environ,SOURCE_DATE_EPOCH=os.environ.get('SOURCE_DATE_EPOCH','1798502400'))
    prefix=f'tang-video_{version}_'
    with tempfile.TemporaryDirectory(dir=out) as work:
        temp=Path(work);records=[]
        kit=res/'runtime.tangkit'
        assert sha(kit)==lock['sha256']
        dst=temp/(prefix+'ubuntu26.04_amd64.tangkit')
        copy(kit,dst)
        deb=temp/(prefix+'amd64.deb')
        tree=temp/'standard'
        installed=stage(tree,notices)
        sp.run(['dpkg-deb','--root-owner-group','-Zzstd','-z8','--threads-max=4','--build',tree,deb],env=env,check=True)
        size=deb.stat().st_size
        print(json.dumps(dict(deb=deb.name,installedKiB=installed,bytes=size,MiB=round(size/2**20,2),sha256=sha(deb))),flush=True)
        assert size<=100*2**20
        records=[deb,dst]
        checksum=''.join(f'{sha(f)}  {f.name}\n' for f in sorted(records))
        for f in records:f.replace(out/f.name)
        old=out/'SHA256SUMS'
        if old.exists() and prefix not in old.read_text():
            from promote import checked
            previous,_=checked(out)
            backup=out/('SHA256SUMS-'+previous)
            assert not backup.exists() or sha(old)==sha(backup)
            if not backup.exists():
                copy(old,backup)
        write(temp/'SHA256SUMS',checksum)
        (temp/'SHA256SUMS').replace(old)
        sp.run(['sha256sum','-c','SHA256SUMS'],cwd=out,check=True)
if __name__=='__main__':main()
