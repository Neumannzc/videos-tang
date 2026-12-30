"""Rebuild the standard installer from the native allowlist and pinned media kit.
Optional local compiler cache and crate registry are inherited. No target,
legacy backend, working directory, user catalog or test double is copied.
"""
from pathlib import Path
from harness import ROOT,sha,emit
from version_data import VERSION
import argparse
import json
import os
import shutil
import subprocess
import tempfile
import time

FILES = (
    'Cargo.toml','Cargo.lock','package.json','package-lock.json','tsconfig.json','启动.sh',
    'apps/cli/Cargo.toml','apps/desktop/Cargo.toml','apps/desktop/build.rs','apps/desktop/native.js',
    'apps/desktop/tauri.conf.json','packages/core/native-contracts.ts','packages/core/types.ts',
    'packages/core/formats.ts','packages/studio/model.ts','packages/studio/composite.ts',
    'packages/studio/subtitles.ts','packages/workflow/model.ts',
    'connectors/bridge.py','dowloud-materials/sources.py','dowloud-materials/download.py',
    'packaging/ubuntu-constraints.txt','packaging/tang-video.desktop','packaging/wheels.json',
    'docs/原生版使用说明.md',
)
DIRS = (
    'apps/engine','apps/cli/src','apps/desktop/src','apps/desktop/native','apps/desktop/assets',
    'apps/desktop/renderer','crates/tang-protocol','packaging/native',
)


def files():
    paths=set(map(Path,FILES))
    for directory in DIRS:
        for f in (ROOT/directory).rglob('*'):
            if f.is_file() and '__pycache__' not in f.parts and f.suffix not in ('.pyc','.log'):
                assert f.suffix in ('.toml','.rs','.ts','.tsx','.h','.c','.json','.txt','.md',
                                    '.sql','.py','.sh','.mjs','.svg','.png','.html','.css') or f.name.startswith('LICENSE'),f
                paths.add(f.relative_to(ROOT))
    return sorted(paths)


def build(args):
    before=time.monotonic()
    packages=args.packages.resolve()
    clean=tempfile.TemporaryDirectory(prefix='tang-build-',dir='/tmp')
    with clean as d:
        dest=Path(d)
        env=dict(os.environ,CARGO_NET_OFFLINE='true',CARGO_TARGET_DIR=str(dest/'target'),
                 TANG_KITS=str(packages),NODE_PATH='',npm_config_cache=str(ROOT/'.build/npm'))
        for var in ('TANG_RESOURCES','TANG_BUILD_DIR','TANG_BIN','NODE_OPTIONS'):
            env.pop(var,None)
        # The isolated source path differs from the one in the parent's
        # env.sh. Preserve the upstream registry and any custom flags.
        if 'CARGO_ENCODED_RUSTFLAGS' in env:
            flags=env['CARGO_ENCODED_RUSTFLAGS'].split('\x1f')
            original=f'--remap-path-prefix={ROOT}=/tang/src'
            env['CARGO_ENCODED_RUSTFLAGS']='\x1f'.join(
                f'--remap-path-prefix={dest}=/tang/src' if f==original else f for f in flags)
        def run(*args):
            subprocess.run(args,cwd=dest,env=env,check=True)
        inputs={}
        for f in files():
            assert not (ROOT/f).is_symlink()
            (dest/f).parent.mkdir(exist_ok=True,parents=True)
            shutil.copy2(ROOT/f,dest/f)
            inputs[f.as_posix()]=sha(dest/f)
        assert not any((dest/file).exists() for file in ('dist','target','tests','node_modules','native-dist','apps/desktop/main','.build'))
        run('npm','ci','--ignore-scripts','--offline','--no-audit','--no-fund')
        run('npm','run','package:deb','--','--output','built')
        run('cargo','test','--offline','--workspace','--locked','--release')
        for b in ('tangd','tang-video-cli'):
            assert subprocess.check_output([dest/'native-dist'/b,'--version'],env=env,text=True).strip()==VERSION
        def tree(directory):
            return {str(f.relative_to(directory)):sha(f) for f in sorted(directory.rglob('*')) if f.is_file()}
        def manifest(directory):
            return {s.split('  ')[1]:s.split('  ')[0] for s in (directory/'SHA256SUMS').read_text().splitlines()}
        here=manifest(dest/'built')
        there=manifest(packages)
        assert set(here)==set(there) and len(here)==2
        for k in here:
            assert sha(dest/'built'/k)==here[k] and sha(packages/k)==there[k]
            if k.endswith('.tangkit'):
                assert here[k]==there[k]
        web='apps/desktop/web'
        assert tree(dest/web)==tree(ROOT/web)
        native=tree(dest/'native-dist')
        reference=tree(ROOT/'native-dist')
        assert native.keys()==reference.keys()
        changes=[f for f in native if native[f]!=reference[f]]
        assert set(changes)<={'tang-video','tangd','tang-video-cli'},changes
        report=dict(version=VERSION,inputs=inputs,timeSeconds=round(time.monotonic()-before,2),offline=True,
                    legacyFiles=0,matchedWeb=True,matchedResources=True,changedExecutables=changes,
                    cleanPackages=here,testedPackages=there,bitIdentical=here==there)
        if args.out:
            args.out.parent.mkdir(parents=True,exist_ok=True)
            args.out.write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n')
        emit(version=VERSION,inputs=len(inputs),changedExecutables=changes,bitIdentical=here==there,
             seconds=report['timeSeconds'])


if __name__=='__main__':
    if not __debug__:raise SystemExit('需要启用断言')
    p=argparse.ArgumentParser()
    p.add_argument('--packages',type=Path,default=ROOT/'release')
    p.add_argument('--out',type=Path)
    build(p.parse_args())
