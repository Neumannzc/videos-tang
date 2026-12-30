"""Repeatable source, package, UI, recovery, suites.

Start with bash tests/native/run.sh. Each process has a separate log. UI
fixtures never connect to the interactive user display or sound devices.
"""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
from version_data import VERSION

ROOT = Path(__file__).resolve().parents[2]
NATIVE = ROOT/'.build/native'
OUT = Path(os.getenv('TANG_PACKAGES_DIR', NATIVE/'packages')).resolve()
LOG = Path(os.getenv('TANG_RESULTS', NATIVE/'runs'/time.strftime('%Y%m%d-%H%M%S'))).resolve()
COMMON = 'guide connections catalog health recovery space candidates text_reply upgrade backup offline intelligence frame_order luma visibility media studio splits timeline shot_bench'.split()
COMMON += 'review review_quality transcript exchange quickcut previews final_reuse'.split()
WORKFLOWS = 'catalog_pages frame_step review_ui transcript_ui exchange_ui quickcut_ui previews_ui'.split()
WORKFLOWS += 'studio_edits studio_layers studio_journey studio_long studio_range studio_overview studio_text'.split()
WORKFLOWS += 'studio_projects studio_proxy studio_seek studio_playback studio_voice'.split()
GROUPS = 'desktop panels daily studio gestures reconnect screens storage-ui production-ui automation background upgrade-ui'.split()
FAULTS = 'sites transfer collection decisions story crash integrity'.split()
VOICE = ROOT/'.build/intelligence/zh.wav'
TARGET = Path(os.environ.get('CARGO_TARGET_DIR',ROOT/'target')).resolve()
SOURCE = {'TANG_BIN':str(TARGET/'release'),'TANG_RESOURCES':str(ROOT/'native-dist/resources')}


def invoke(name, command, env=None, *, log=True):
    print('→',name,flush=True)
    start=time.perf_counter()
    filename=LOG/(name+'.log')
    with filename.open('wb') as out:
        rc=subprocess.run(command,cwd=ROOT,env={**os.environ,**SOURCE,**(env or {})},
                          stdout=out,stderr=subprocess.STDOUT).returncode
    elapsed=round(time.perf_counter()-start,2)
    with (LOG/'results.jsonl').open('a') as fp:
        print(json.dumps(dict(name=name,code=rc,seconds=elapsed)),file=fp)
    if rc:
        print(filename.read_text(errors='replace')[-2500:],file=sys.stderr)
        raise SystemExit(f'{name} 失败，退出码 {rc}。请检查 {filename}')
    if log:
        print(f'  ✓ {elapsed:.2f} s',flush=True)


def script(key,*args,env=None,prefix=''):
    invoke(prefix+key,[sys.executable,f'tests/native/{key}.py',*args],env)


def fast():
    invoke('web',['npm','run','typecheck'])
    invoke('bindings',['cargo','run','-q','--locked','--release','-p','tang-protocol','--example','bindings','--','--check'])
    invoke('unit',['cargo','test','--locked','--release','--workspace'])
    invoke('editor',['node','--test','--test-isolation=none','tests/native/editor.test.mjs'])
    invoke('preview',['node','--test','--test-isolation=none','tests/native/preview.test.mjs'])
    invoke('chat-message',['node','--test','--test-isolation=none','tests/native/chat-message.test.mjs'])
    script('repaint')
    script('coverage')


def fixtures():
    if not VOICE.is_file() or hashlib.sha256(VOICE.read_bytes()).hexdigest()!='b77f1794fe374a0ba1ee1dc458bfaf9349496cbbfc32780c50ba3c5a7ad8e373':
        raise SystemExit('缺少锁定的中文语音测试样本，请按开发说明准备 .build/intelligence/zh.wav。')
    from patterns import CASES,folder
    if any(not (folder()/(k+'.mp4')).is_file() for k in CASES):
        script('patterns')


def core():
    fixtures()
    for key in ['runtime','model_store',*COMMON]:
        script(key)


def ui(prefix='source-',env=None):
    fixtures()
    run={**(env or {}),'TANG_PRIVATE_XVFB':'1','GDK_BACKEND':'x11','XDG_SESSION_TYPE':'x11',
         'WEBKIT_DISABLE_DMABUF_RENDERER':'1','LIBGL_ALWAYS_SOFTWARE':'1',
         'TANG_SHOTS_DIR':str(LOG/(prefix+'screens'))}
    display=['bash','tests/native/audio.sh','xvfb-run','-a','-s','-screen 0 1600x1050x24 -nolisten tcp',sys.executable]
    invoke(prefix+'ui',[*display,'tests/native/desktop.py',*GROUPS],run)
    invoke(prefix+'rates',[*display,'tests/native/rates.py'],run)
    invoke(prefix+'lifetime',[*display,'tests/native/desktop_lifetime.py'],run)
    invoke(prefix+'native-preview',[*display,'tests/native/native_preview.py'],
           {**run,'TANG_AUDIO_ACTIVE':'1'})
    for key in WORKFLOWS:
        invoke(prefix+key,[*display,f'tests/native/{key}.py'],run)
    if prefix=='installed-':
        invoke('installed-switches',[*display,'tests/native/rates.py','--stress','10'],
               {**run,'TANG_AUDIO_ACTIVE':'1'})


def faults():
    fixtures()
    invoke('fault-build',['cargo','build','--locked','--profile','acceptance','-p','tangd','--features','fault-injection'])
    env={'TANG_BIN':str(TARGET/'acceptance')}
    for key in FAULTS:
        script(key,env=env,prefix='fault-')
    script('recovery','--faults',env=env,prefix='fault-')


def check_packages():
    for row in (OUT/'SHA256SUMS').read_text().splitlines():
        digest,name=row.split('  ')
        if Path(name).name!=name:
            raise ValueError(name)
        with (OUT/name).open('rb') as fp:
            if hashlib.file_digest(fp,'sha256').hexdigest()!=digest:
                raise ValueError(f'组件校验失败 {name}')


def installed():
    check_packages()
    fixtures()
    with tempfile.TemporaryDirectory(dir=NATIVE) as tmp:
        deb=OUT/f'tang-video_{VERSION}_amd64.deb'
        base=Path(tmp)/'standard'
        invoke('unpack-standard',['dpkg-deb','-x',str(deb),str(base)])
        binary=base/'opt/tang-video'
        run={'TANG_BIN':str(binary),'TANG_RESOURCES':str(binary/'resources')}
        assert not (binary/'resources/models').exists()
        assert not list(binary.rglob('*.onnx'))
        for key in ['model_store',*COMMON,'idle']:
            script(key,env=run,prefix='installed-')
        ui('installed-',run)


def guests():
    check_packages()
    fixtures()
    script('guest_disks',env={'TANG_PACKAGES_DIR':str(OUT)})
    try:
        invoke('ubuntu',['bash','tests/native/guest-boot.sh'])
    finally:
        if (NATIVE/'guest/guest.log').exists():
            shutil.copy2(NATIVE/'guest/guest.log',LOG/'guest.log')


def main(key):
    if not __debug__:
        raise SystemExit('验收不能禁用断言')
    LOG.mkdir(parents=True,exist_ok=True)
    print('验收记录',LOG,flush=True)
    tasks={'quick':[fast],'core':[fast,core],'faults':[faults],'ui':[ui],
           'installed':[installed],'ubuntu':[guests],
           'all':[fast,core,faults,ui,installed,guests]}
    for task in tasks[key]:
        task()
    print('验收通过',LOG,flush=True)


if __name__=='__main__':
    main(sys.argv[1])
