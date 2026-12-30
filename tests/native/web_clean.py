"""Verify the renderer does not depend on legacy root node_modules."""
from harness import *
import argparse
import shutil


def run(offline):
    with tempfile.TemporaryDirectory(prefix='tang-clean-web-') as tmp:
        stage=Path(tmp)
        for name in ('package.json','package-lock.json','tsconfig.json','packaging/native/web.mjs',
                     'apps/desktop/native.js','packages/core/native-contracts.ts',
                     'packages/core/types.ts','packages/core/formats.ts','packages/workflow/model.ts',
                     'packages/studio/model.ts','packages/studio/composite.ts','packages/studio/subtitles.ts'):
            dst=stage/name
            dst.parent.mkdir(parents=True,exist_ok=True)
            shutil.copyfile(ROOT/name,dst)
        for name in ('apps/desktop/assets','apps/desktop/renderer'):
            shutil.copytree(ROOT/name,stage/name)
        def npm(*args):
            try:
                return checked(['npm',*args],cwd=stage,env={**os.environ,'NODE_PATH':'','npm_config_cache':str(ROOT/'.build/npm')})
            except subprocess.CalledProcessError as err:
                print(err.stdout.decode(errors='replace')[-3000:])
                raise
        npm('ci','--no-audit','--no-fund','--ignore-scripts',*(['--offline'] if offline else []))
        npm('run','typecheck')
        npm('run','build:web')
        frame=Path('apps/desktop/web')
        hashes=lambda base:{f.name:sha(f) for f in sorted((base/frame).iterdir()) if f.is_file()}
        packages=json.loads(npm('ls','--depth=0','--json'))
        prod=json.loads(npm('ls','--omit=dev','--json'))
        assert not prod.get('dependencies')
        output=hashes(stage)
        assert output and hashes(ROOT)==output
        emit(dev={name:meta['version'] for name,meta in packages['dependencies'].items()},
             production=[],bundle=output)


if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--offline',action='store_true')
    run(parser.parse_args().offline)
