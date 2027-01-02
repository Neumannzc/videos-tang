"""Verify the renderer does not depend on legacy root node_modules."""
from harness import *
from build_clean import files
import argparse
import shutil


def run(offline):
    with tempfile.TemporaryDirectory(prefix='tang-clean-web-') as tmp:
        stage=Path(tmp)
        for name in files(web_only=True):
            dst=stage/name
            dst.parent.mkdir(parents=True,exist_ok=True)
            shutil.copyfile(ROOT/name,dst)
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
        def hashes(base):
            web=base/frame
            return {f.relative_to(web).as_posix():sha(f) for f in sorted(web.rglob('*')) if f.is_file()}
        packages=json.loads(npm('ls','--depth=0','--json'))
        prod=json.loads(npm('ls','--omit=dev','--json'))
        assert not prod.get('dependencies')
        output=hashes(stage)
        assert output and hashes(ROOT)==output
        emit(dev={name:meta['version'] for name,meta in packages['dependencies'].items()},
             production=[],bundle=output)


if __name__=='__main__':
    if not __debug__:raise SystemExit('需要启用断言')
    parser=argparse.ArgumentParser()
    parser.add_argument('--offline',action='store_true')
    run(parser.parse_args().offline)
