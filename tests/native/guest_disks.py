"""Disposable read-only payload disks. The guest never sees host folders."""
from pathlib import Path
from harness import model_pack
from upgrade import legacy_fixture
from tempfile import TemporaryDirectory
import json,os,subprocess as sp,shutil,hashlib,tomllib
HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[1]
VM=ROOT/'.build/vm'
G=ROOT/'.build/native/guest'
OUT=Path(os.getenv('TANG_PACKAGES_DIR',G.parent/'packages')).resolve()
assert os.geteuid()!=0
run=lambda *cmd,**kw:sp.run(list(map(str,cmd)),check=True,**kw)
def make(name,size,source):
    with TemporaryDirectory(dir=G) as d:
        tmp=Path(d)/'disk.img'
        with tmp.open('xb') as out:out.truncate(size*2**20)
        run('/usr/sbin/mkfs.ext4','-q','-F','-d',source,tmp)
        tmp.replace(G/name)
archive='ubuntu-base-26.04.1-base-amd64.tar.gz'
run('gpgv','--keyring','/usr/share/keyrings/ubuntu-archive-keyring.gpg','SHA256SUMS.gpg','SHA256SUMS',cwd=VM)
line=next(row for row in (VM/'SHA256SUMS').read_text().splitlines() if row.endswith(' *'+archive))
run('sha256sum','-c','-',input=line+'\n',text=True,cwd=VM)
if not (G/'base.img').exists():
    make('base.img',8200,VM/archive)
    run('/usr/sbin/debugfs','-w','-R','write '+str(HERE.parent/'ubuntu/init.sh')+' /tang-test-init',G/'base.img')
    run('/usr/sbin/debugfs','-w','-R','set_inode_field /tang-test-init mode 0100755',G/'base.img')
files=[]
for line in (G/'guest.list').read_text().splitlines():
    if not line.startswith("'"):continue
    _,name,size,*rest=line.split()
    path=G/'debs'/name
    assert path.is_file() and path.stat().st_size==int(size),name
    if rest and rest[0].startswith('MD5Sum:'):
        with path.open('rb') as f:assert hashlib.file_digest(f,'md5').hexdigest()==rest[0].split(':')[-1]
    files.append(name)
assert len(files)>300 and set(files)=={f.name for f in (G/'debs').glob('*.deb')}
manifest='\n'.join(f'{k} {(G/"debs"/k).stat().st_mtime_ns}' for k in sorted(files))
if not (G/'dependencies.img').exists() or not (G/'cache.list').is_file() or manifest!=(G/'cache.list').read_text():
    make('dependencies.img',375,G/'debs')
    (G/'cache.list').write_text(manifest)
if os.getenv('TANG_VM_PREPARE'):quit()
version=tomllib.loads((ROOT/'Cargo.toml').read_text())['workspace']['package']['version']
run('sha256sum','-c','SHA256SUMS',cwd=OUT)
with TemporaryDirectory(dir=G) as td:
    share=Path(td);share.chmod(0o755)
    def copy(path,name):
        target=share/name
        shutil.copyfile(path,target);target.chmod(0o644)
    for name in ['guest.sh','guest_desktop.sh','guest_ui.py','webdriver.py','harness.py']:
        copy(HERE/name,name)
    # /test is a read-only disk. Even SQLite side files cannot be created
    # there when the installed application recognises this old workspace.
    legacy=share/'legacy'
    legacy_fixture(legacy,2)
    for path in [legacy,*legacy.rglob('*')]:
        path.chmod(0o755 if path.is_dir() else 0o644)
    copy(VM/'source.mp4','source.mp4')
    copy(ROOT/'.build/intelligence/zh.wav','voice.wav')
    prefix=f'tang-video_{version}_'
    copy(OUT/(prefix+'amd64.deb'),'standard.deb')
    for key in ('cpu','clip-int8','sensevoice-int8'):
        copy(model_pack(key),key+'.tangmodel')
    copy(OUT/(prefix+'ubuntu26.04_amd64.tangkit'),'runtime.tangkit')
    print('Guest input files',len(list(share.iterdir())))
    make('tests.img',int(sum(x.stat().st_size for x in share.iterdir())/2**20*1.12)+100,share)
