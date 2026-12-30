"""Verify the single Ubuntu package, repair kit, and optional model distribution."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tarfile
import tempfile

from version_data import ROOT, VERSION


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def checksums(folder, expected):
    manifest = folder/'SHA256SUMS'
    assert manifest.is_file() and not manifest.is_symlink(), manifest
    remaining = set(expected)
    for row in manifest.read_text().splitlines():
        sha, name = row.split('  ')
        assert name in remaining, name
        remaining.remove(name)
        path = folder/name
        assert path.is_file() and not path.is_symlink() and digest(path) == sha, name
    assert not remaining, remaining


def application(folder):
    prefix = f'tang-video_{VERSION}_'
    deb = folder/(prefix+'amd64.deb')
    repair = folder/(prefix+'ubuntu26.04_amd64.tangkit')
    assert list(folder.rglob('*.deb')) == [deb], '发行目录只应有一个标准版安装包'
    assert list(folder.rglob('*.tangkit')) == [repair]
    checksums(folder, [deb.name, repair.name])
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
        assert json.loads((resources/'parts.json').read_text()) == lock
        expected = {'parts.json', 'runtime.tangkit', 'libtangdecode.so', 'gstreamer/libgsttangmedia.so'}
        for name, sha in lock['connectors'].items():
            assert digest(resources/'connectors'/name) == sha
            expected.add('connectors/'+name)
        assert {str(p.relative_to(resources)) for p in resources.rglob('*') if p.is_file()} == expected
        for p in Path(temp).rglob('*'):
            assert not p.name.startswith(('libonnxruntime', 'libsherpa', 'libcuda', 'libcudnn'))
            assert p.suffix not in {'.onnx', '.tangmodel', '.gguf'} and p.name != 'models'
        assert {p.name for p in app.iterdir()} == {'tang-video', 'tangd', 'tang-video-cli', 'resources'}
        assert (Path(temp)/'usr/share/doc/tang-video/README.zh_CN.md').read_bytes() == (ROOT/'docs/原生版使用说明.md').read_bytes()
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
