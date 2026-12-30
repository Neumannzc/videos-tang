"""Copy the tested bytes into a local release folder, preserving earlier editions."""
import argparse
import hashlib
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[2]
VERSION = tomllib.loads((ROOT/'Cargo.toml').read_text())['workspace']['package']['version']
NAMES = {f'tang-video_{VERSION}_{suffix}' for suffix in ('amd64.deb','ubuntu26.04_amd64.tangkit')}


def sha(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f,'sha256').hexdigest()


def checked(directory):
    path=directory/'SHA256SUMS'
    if path.is_symlink() or not path.is_file():
        raise ValueError(f'缺少清单 {path}')
    versions=set()
    table={}
    for row in path.read_text().splitlines():
        dig,name=row.split('  ')
        part=re.fullmatch(r'tang-video_(\d+\.\d+\.\d+)_[\w.]+\.(?:deb|tangkit)',name)
        src=directory/name
        if not part or name in table or src.is_symlink() or sha(src)!=dig:
            raise ValueError(f'文件或校验值异常 {name}')
        versions.add(part[1])
        table[name]=dig
    if len(versions)!=1:
        raise ValueError('一份清单只能对应一个版本')
    return versions.pop(),table


def promote(source,dest):
    version,files=checked(source)
    if version!=VERSION or set(files)!=NAMES or source==dest:
        raise ValueError('请指定包含当前版本标准安装包和媒体组件的独立目录')
    for name in sorted(files):
        if name.endswith('.deb'):
            for field,expected in [('Version',VERSION),('Architecture','amd64'),('Package','tang-video')]:
                value=subprocess.check_output(['dpkg-deb','-f',source/name,field],text=True).strip()
                if value!=expected:
                    raise ValueError(f'{name} · {field}')
    dest.mkdir(parents=True,exist_ok=True)
    manifest=dest/'SHA256SUMS'
    backup=None
    if manifest.exists():
        previous,stored=checked(dest)
        if previous!=version:
            backup=dest/('SHA256SUMS-'+previous)
            if backup.is_symlink() or (backup.exists() and sha(backup)!=sha(manifest)):
                raise ValueError(f'旧版本清单有变动 {backup}')
        elif files!=stored:
            raise ValueError('此版本已有其他成品，请更换目录或先升版本')
    with tempfile.TemporaryDirectory(dir=dest) as tmp:
        stage=Path(tmp)
        for name,digest in files.items():
            path=dest/name
            if path.is_symlink() or (path.exists() and sha(path)!=digest):
                raise ValueError(f'目标位置已有不同文件 {name}')
            if path.exists():
                continue
            shutil.copyfile(source/name,stage/name)
            if sha(stage/name)!=digest:
                raise ValueError(name)
        shutil.copyfile(source/'SHA256SUMS',stage/'SHA256SUMS')
        if (stage/'SHA256SUMS').read_text().splitlines()!=[f'{v}  {k}' for k,v in files.items()]:
            raise ValueError('源清单在复制过程中发生变化')
        if backup and not backup.exists():
            shutil.copyfile(manifest,stage/backup.name)
            (stage/backup.name).replace(backup)
        for name in files:
            if (stage/name).exists():
                (stage/name).replace(dest/name)
        (stage/'SHA256SUMS').replace(manifest)
    if checked(dest)!=(version,files):
        raise ValueError('校验未通过')
    print(f'本地交付 {version} · {len(files)} 个文件均已校验 · {dest}')


if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('--from-dir',type=Path,default=ROOT/'.build/native/packages')
    p.add_argument('--output',type=Path,default=ROOT/'release')
    args=p.parse_args()
    promote(args.from_dir.resolve(),args.output.resolve())
