"""Execute the three documented CLI examples with JPEG-independent synthetic video."""
from harness import *
import re


def run():
    guide=(ROOT/'docs/原生版使用说明.md').read_text()
    rows=dict(re.findall(r'<!-- example:(\w+) -->\n```bash\n(.*?)\n```',guide,re.S))
    assert list(rows)==['review','approve','list']
    with tempfile.TemporaryDirectory(prefix='tang-guide-') as d:
        home=Path(d)
        env=isolated(home)
        env['PATH']=f'{BIN}:/usr/bin:/bin'
        src=home/'Videos'
        src.mkdir()
        for i,name in enumerate(['街景','海边']):
            fixture(home,i,360,640,duration=4.4).rename(src/(name+'.mp4'))
        work=home/'棠剪示例库'
        try:
            script='set -euo pipefail\n'+'\n'.join(rows.values())
            stdout=checked(['/bin/bash','-c',script],cwd=home,env=env,timeout=180)
            assert b'previewPath' in stdout and b'manifestPath' in stdout and b'"event":"ready"' in stdout
            media,=(work/'exports').glob('*.mp4')
            sheet,=(work/'exports').glob('*.sources.json')
            data=json.loads(sheet.read_text())
            assert data['sha256']==sha(media)
            assert [c['firstVisibleFrame'] for c in data['clips']]==[0,90]
            assert int(frames(media)[0]['nb_read_frames'])==180
            emit(examples=list(rows),frames=180,visibleSources=2,manifestVerified=True)
        finally:
            subprocess.run([BIN/'tang-video-cli','-w',work,'shutdown','{"interrupt":true}'],env=env,stdout=subprocess.DEVNULL)


if __name__=='__main__':run()
