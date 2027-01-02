"""Build the locked desktop resources and isolated collection runtime."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib
import os

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).parent
OUT = Path(os.getenv('TANG_BUILD_DIR', ROOT/'native-dist'))/'resources'
LOCK = HERE / 'parts.json'
PLUGIN = 'libgsttangmedia.so'
VERSION = tomllib.loads((ROOT/'Cargo.toml').read_text())['workspace']['package']['version']


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def copy(src, target):
    target.parent.mkdir(parents=True, exist_ok=True)
    if not target.is_file() or digest(target) != digest(src):
        shutil.copyfile(src, target)


def released_kit(entry, output):
    path = Path(os.getenv('TANG_KITS', ROOT/'release')) / (
        f'tang-video_{VERSION}_ubuntu26.04_amd64.tangkit')
    if not path.exists():
        return False
    if path.stat().st_size != entry['size'] or digest(path) != entry['sha256']:
        raise SystemExit(f'组件校验失败 · {path}')
    copy(path, output/'runtime.tangkit')
    return True


def prepare(output, refresh):
    lock = {} if refresh else json.loads(LOCK.read_text())
    base = ROOT / '.build'
    if not refresh and released_kit(lock, output):
        meta = {k: v for k, v in lock.items() if k != 'connectors'}
    else:
        if not (base/'runtime.json').is_file() or not (base/'runtime.tangkit').is_file():
            raise SystemExit('缺少采集和媒体组件。请提供发行版组件目录 TANG_KITS 或先运行 npm run runtime。')
        meta = json.loads((base / 'runtime.json').read_text())
        if meta['sha256'] != digest(base / 'runtime.tangkit'):
            raise SystemExit('本地运行组件校验失败')
        copy(base / 'runtime.tangkit', output / 'runtime.tangkit')
    plugin = output / 'gstreamer' / PLUGIN
    plugin.parent.mkdir(parents=True, exist_ok=True)
    flags = subprocess.check_output(['pkg-config', '--cflags', '--libs', 'gstreamer-base-1.0'], text=True)
    cc=['cc','-O2','-fPIC','-shared','-Werror','-Wall','-Wextra','-Wl,-z,relro,-z,now',f'-ffile-prefix-map={ROOT}/=']
    subprocess.run([*cc, f'-DTANG_VERSION="{VERSION}"',
                    ROOT/'apps/desktop/native/tangmedia.c', *flags.split(), '-o', plugin], check=True)
    flags = subprocess.check_output(['pkg-config', '--cflags', '--libs', 'libavformat', 'libavcodec', 'libswscale', 'libavutil'], text=True)
    subprocess.run([*cc,
                    ROOT/'apps/engine/native/timing.c', *flags.split(), '-o', output/'libtangdecode.so'], check=True)
    for name in ('bridge.py', 'sources.py', 'download.py', 'labels.json'):
        src = ROOT / {'bridge.py': 'connectors', 'labels.json': 'packaging/native'}.get(name, 'dowloud-materials') / name
        dst = output / 'connectors' / name
        if name == 'download.py':
            # No implicit system JS runtime in the native application.
            js = 'js_runtimes={"node": {"path": os.environ["TANG_NODE"]} if "TANG_NODE" in os.environ else {}}'
            code = src.read_text()
            if code.count(js) != 1:
                raise SystemExit('请核对下载器的独立 JavaScript 运行时配置')
            dst.write_text(code.replace(js, 'js_runtimes={}'))
        else:
            copy(src, dst)
    meta['connectors'] = {f.name: digest(f) for f in sorted((output / 'connectors').iterdir()) if f.is_file()}
    if refresh:
        (output/'parts.json').write_text(json.dumps(meta, indent=2, sort_keys=True)+'\n')
    elif meta != lock:
        raise SystemExit('组件内容变化，请先核对来源和校验值。')
    else:
        copy(LOCK, output/'parts.json')


def main():
    args = argparse.ArgumentParser()
    args.add_argument('--refresh-lock', action='store_true')
    flag = args.parse_args()
    # Validate every generated file before changing the working application.
    # Replacing a library also keeps any already mapped copy intact.
    OUT.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=OUT.parent) as work:
        stage = Path(work)
        prepare(stage, flag.refresh_lock)
        items = [p for p in stage.rglob('*') if p.is_file()]
        for src in sorted(items, key=lambda p: p.name == 'parts.json'):
            dst = OUT / src.relative_to(stage)
            dst.parent.mkdir(parents=True, exist_ok=True)
            if dst.is_symlink() or not dst.is_file() or digest(src) != digest(dst):
                src.replace(dst)
        if flag.refresh_lock:
            copy(OUT/'parts.json', LOCK)


if __name__ == '__main__':
    main()
