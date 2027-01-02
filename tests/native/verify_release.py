"""Verify the single Ubuntu package, repair kit, and optional model distribution."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tarfile
import tempfile

from version_data import ROOT, VERSION


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def checksums(folder, expected, filename='SHA256SUMS'):
    manifest = folder/filename
    assert manifest.is_file() and not manifest.is_symlink(), manifest
    remaining = set(expected)
    verified = {}
    for row in manifest.read_text().splitlines():
        sha, name = row.split('  ')
        assert name in remaining, name
        remaining.remove(name)
        path = folder/name
        assert path.is_file() and not path.is_symlink() and digest(path) == sha, name
        verified[name] = sha
    assert not remaining, remaining
    return verified


def application_files(version):
    prefix = f'tang-video_{version}_'
    return [prefix+'amd64.deb', prefix+'ubuntu26.04_amd64.tangkit']


def application_checksums(folder):
    active = checksums(folder, application_files(VERSION))
    # package.py and promote.py retain previous builds with their own manifest.
    # Every local package must belong to exactly one verified release.
    allowed = set(active)
    for manifest in folder.glob('SHA256SUMS-*'):
        version = manifest.name.removeprefix('SHA256SUMS-')
        assert re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+', version), manifest
        assert tuple(map(int, version.split('.'))) < tuple(map(int, VERSION.split('.'))), manifest
        allowed.update(checksums(folder, application_files(version), manifest.name))
    present = {p.relative_to(folder).as_posix() for ext in ('*.deb', '*.tangkit') for p in folder.rglob(ext)}
    assert present == allowed, present ^ allowed
    return active


def application(folder):
    prefix = f'tang-video_{VERSION}_'
    deb = folder/(prefix+'amd64.deb')
    repair = folder/(prefix+'ubuntu26.04_amd64.tangkit')
    application_checksums(folder)
    assert deb.stat().st_size <= 100 * 2**20
    lock = json.loads((ROOT/'packaging/native/parts.json').read_text())
    assert digest(repair) == lock['sha256'] and repair.stat().st_size == lock['size']
    assert set(lock['items']) == {'python', 'media', 'base', 'bili'}
    for field, expected in [('Version', VERSION), ('Package', 'tang-video'), ('Architecture', 'amd64')]:
        assert subprocess.check_output(['dpkg-deb', '-f', deb, field], text=True).strip() == expected
    with tempfile.TemporaryDirectory() as temp:
        subprocess.run(['dpkg-deb', '-x', deb, temp], check=True)
        app = Path(temp)/'opt/tang-video'
        resources = app/'resources'
        assert digest(resources/'runtime.tangkit') == lock['sha256']
        assert json.loads((resources/'parts.json').read_text()) == lock, (
            f'{deb} 内的组件清单与当前源码不一致。请重新构建，使用 --packages 指定对应的候选包目录。')
        expected = {'parts.json', 'runtime.tangkit', 'libtangdecode.so', 'gstreamer/libgsttangmedia.so'}
        for name, sha in lock['connectors'].items():
            assert digest(resources/'connectors'/name) == sha
            expected.add('connectors/'+name)
        assert {str(p.relative_to(resources)) for p in resources.rglob('*') if p.is_file()} == expected
        for p in Path(temp).rglob('*'):
            assert not p.name.startswith(('libonnxruntime', 'libsherpa', 'libcuda', 'libcudnn'))
            assert p.suffix not in {'.onnx', '.tangmodel', '.gguf'} and p.name != 'models'
        assert {p.name for p in app.iterdir()} == {'tang-video', 'tangd', 'tang-video-cli', 'resources'}
        assert (Path(temp)/'usr/share/doc/tang-video/README.zh_CN.md').read_bytes() == (ROOT/'docs/原生版使用说明.md').read_bytes(), (
            f'{deb} 内的使用说明与当前源码不一致。请核对源码版本和 --packages 目录。')
    print(f'{deb.name} · {deb.stat().st_size/2**20:.2f} MiB · 已核对媒体组件与安装内容')


def components(folder):
    catalog = json.loads((ROOT/'packaging/native/models.json').read_text())
    expected = {key+'.tangmodel' for key in catalog}
    assert expected == {p.name for p in folder.glob('*.tangmodel')}
    assert len(catalog) == 7
    checksums(folder, expected)
    for key, item in catalog.items():
        assert item['verified'] and set(item['requires']) <= set(catalog)
        assert item['platform'] == 'linux-x86_64'
        files = item['files'].copy()
        with tarfile.open(folder/(key+'.tangmodel'), 'r:') as archive:
            for member in archive:
                assert member.isfile() and member.name in files, (key, member.name)
                spec = files.pop(member.name)
                assert member.size == spec['bytes']
                with archive.extractfile(member) as stream:
                    assert hashlib.file_digest(stream, 'sha256').hexdigest() == spec['sha256']
        assert not files, files
        print(f'{key} · 已核对组件及全部文件')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--packages', type=Path, default=ROOT/'release')
    parser.add_argument('--models', type=Path, help='核对独立的七项组件及其清单')
    args = parser.parse_args()
    if not __debug__:
        raise SystemExit('请启用 Python 断言')
    subprocess.run(['python3', '-B', ROOT/'tests/native/coverage.py'], check=True)
    application(args.packages)
    if args.models:
        components(args.models)


if __name__ == '__main__':
    main()
