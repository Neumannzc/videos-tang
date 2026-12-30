"""Launch a normal desktop with a one-session provider and six sample clips.

The local server and the desktop profile are disposable. Only the newly created
project workspace survives. There is no automatic request, approval or fallback
to an online provider. The interactive path never imports any UI test driver.
"""
from contextlib import contextmanager
from datetime import datetime
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time

from harness import ROOT, isolated, sha, enable_models, model_pack
from local_model import ASK, DIR, MODEL, SERVER, VERSION, server

QUESTIONS = ('列出本项目的所有本地素材。', ASK, '确认导出当前版本的成片。')
BIN = ROOT/'native-dist'


def examples():
    report=ROOT/'docs/benchmarks/1.3.0/boards.jsonl'
    hashes=json.loads(report.read_text().splitlines()[0])['sha256'][:6]
    fixtures=ROOT/'output/acceptance/1.3.0/labels'
    clips=[fixtures/(key[:20]+'.mp4') for key in hashes]
    if len(set(hashes))!=6 or [sha(p) for p in clips]!=hashes:
        raise RuntimeError('验收素材不完整，请先核对分镜标注材料。')
    return clips


def desktop_env(home,binary):
    env=isolated(home)
    env.update(TANG_RESOURCES=str(binary/'resources'),GSETTINGS_BACKEND='memory',
               DBUS_SESSION_BUS_ADDRESS='unix:path='+str(home/'no-session-bus'),
               TANG_IDLE_SECONDS='20',LANG='C.UTF-8',LC_ALL='C.UTF-8')
    # Keep the real display and audio routes when HOME and XDG_RUNTIME_DIR move.
    for k in ('DISPLAY','XAUTHORITY','GDK_BACKEND','XDG_SESSION_TYPE','XDG_CURRENT_DESKTOP',
              'PULSE_SERVER','PULSE_COOKIE','WEBKIT_DISABLE_DMABUF_RENDERER','LIBGL_ALWAYS_SOFTWARE'):
        if k in os.environ:
            env[k]=os.environ[k]
    if 'DISPLAY' in env and 'XAUTHORITY' not in env and (Path.home()/'.Xauthority').is_file():
        env['XAUTHORITY']=str(Path.home()/'.Xauthority')
    runtime=os.environ.get('XDG_RUNTIME_DIR')
    display=os.environ.get('WAYLAND_DISPLAY')
    if display:
        env['WAYLAND_DISPLAY']=str(Path(runtime)/display) if runtime else display
    if runtime and 'PULSE_SERVER' not in env and (Path(runtime)/'pulse/native').is_socket():
        env['PULSE_SERVER']='unix:'+str(Path(runtime)/'pulse/native')
    return env


def cli(binary,env,args,params=None):
    # Send the transient provider key over stdin only.
    cmd=[binary/'tang-video-cli',*args,'-']
    result=subprocess.run(cmd,env=env,input=json.dumps(params or {}).encode(),capture_output=True,timeout=120)
    if not result.stdout:
        raise RuntimeError('命令行未响应，请检查标准安装包与系统依赖。')
    result=json.loads(result.stdout)
    if not result.get('ok'):
        raise RuntimeError(result.get('error','工作区命令执行失败'))
    return result['result']


def engine_socket(env,workspace):
    # Same private path as tang_protocol::socket_for. The media broker has
    # its own protocol, so never treat an arbitrary *.sock as a CLI endpoint.
    key=hashlib.sha256(os.fsencode(workspace.resolve())).hexdigest()[:28]
    return Path(env['XDG_RUNTIME_DIR'])/f'tang-{os.geteuid()}'/(key+'.sock')


def finish(binary,env,workspace):
    # A close with a running export is valid. Wait without interrupting it.
    path=engine_socket(env,workspace)
    args=['--connect',path]
    notified=False
    while path.is_socket():
        try:
            info=cli(binary,env,[*args,'info'])
            if info['root']!=str(workspace):
                raise RuntimeError('试用工作区已切换，保留原有引擎进程。')
            if not info['busy']:
                cli(binary,env,[*args,'shutdown'])
                break
        except RuntimeError:
            # An explicit desktop stop can close the listener before its
            # file is unlinked. Only swallow an error after actual teardown.
            for _ in range(60):
                if not path.is_socket():
                    return
                time.sleep(.05)
            raise
        if not notified:
            print('试用窗口已关闭，等待本次任务保存完毕。',flush=True)
            notified=True
        time.sleep(1)
    for _ in range(260):
        if not path.is_socket():
            return
        time.sleep(.05)
    raise RuntimeError('试用工作区尚未关闭。')


@contextmanager
def prepared(home,workspace,binary,clips):
    if not __debug__:
        raise RuntimeError('请用默认的 Python 运行，以便核对本机服务和模型文件。')
    env=desktop_env(home,binary)
    args=['-w',workspace]
    with server(home) as profile:
        try:
            info=cli(binary,env,[*args,'--init','info'])
            if (info['assets'] or info['version']!=VERSION or info['root']!=str(workspace)
                    or not engine_socket(env,workspace).is_socket()):
                raise RuntimeError('试用需要与验收材料版本一致的新工作区。')
            enable_models(lambda method,params:cli(binary,env,[*args,method],json.loads(json.dumps(params,default=str))),'clip-int8')
            cli(binary,env,[*args,'models'],profile)
            project=cli(binary,env,[*args,'project'],dict(op='create',name='午后'))
            jobs=cli(binary,env,[*args,'import_assets'],dict(project=project,files=list(map(str,clips))))
            ids=[row['asset'] for row in jobs]
            if len(set(ids))!=6 or cli(binary,env,[*args,'list_productions']):
                raise RuntimeError('六条样例素材未能全部导入新项目。')
            # Prime only the disposable account, using the engine-assigned identity.
            prefs=Path(env['XDG_CONFIG_HOME'])/'tang-video/native-preferences.json'
            prefs.parent.mkdir(exist_ok=True)
            prefs.write_text(json.dumps(dict(theme='system',confirmAI=True,category='我的片段',sub='',
                shortcuts=True,workspace=str(workspace),workspaceId=info['workspace'],lastProject=project)))
            yield env,ids
        finally:
            finish(binary,env,workspace)


def launch():
    if len(sys.argv)>1:
        if sys.argv[1:] not in (['--help'],['-h']):
            raise SystemExit('试用入口不会打开现有工作区。运行 ./试用本机Agent.sh --help 查看说明。')
        print('运行 ./试用本机Agent.sh 可用本机 Qwen 和 6 条示例素材试剪。每次创建独立项目。')
        print('需要标准构建和图文组件、图形桌面与 .build/native/local-agent-check/ 中的本机模型。')
        print('临时配置随会话结束移除。项目和交付文件留在 output/trials/ 下。')
        return
    if not (os.getenv('DISPLAY') or os.getenv('WAYLAND_DISPLAY')):
        raise RuntimeError('请在图形桌面运行试用脚本。')
    if not all(f.is_file() for f in (MODEL,SERVER,DIR/'server.tar.gz',BIN/'tang-video',
               BIN/'tang-video-cli',BIN/'tangd',model_pack('clip-int8'),model_pack('cpu'))):
        raise RuntimeError('缺少标准构建和图文组件或本机对话模型，请参阅 docs/原生版构建与复测.md 第 6 节。')
    clips=examples()
    base=ROOT/'output/trials'
    base.mkdir(exist_ok=True,parents=True,mode=0o700)
    folder=Path(tempfile.mkdtemp(prefix=datetime.now().strftime('%Y%m%d-%H%M%S-'),dir=base)).resolve()
    print('试用工作区',folder)
    print('正在校验本地模型并导入 6 条示例素材。')
    with tempfile.TemporaryDirectory(prefix='tang-demo-',dir='/tmp') as tmp:
        with prepared(Path(tmp),folder,BIN,clips) as (env,_):
            print('打开「Agent 对话」，确认项目是「午后」。请保持终端打开。')
            print('可逐条发送以下指令，等回复后再发下一条。制作和导出需要你分别确认。')
            for index,question in enumerate(QUESTIONS,1):
                if index==3:
                    print('\n请先播放审片，核对三个镜头。')
                print(f'\n{index}. {question}')
            subprocess.run([BIN/'tang-video','-w',folder],env=env,check=True)
    print('本地对话服务已停止。下次可用普通启动入口打开本次工作区。')
    print(folder)


if __name__=='__main__':
    # Run the model context's cleanup even if the launching terminal closes.
    def end_session(signum,frame):
        raise SystemExit(128+signum)
    for kind in (signal.SIGHUP,signal.SIGTERM):
        signal.signal(kind,end_session)
    try:
        launch()
    except KeyboardInterrupt:
        raise SystemExit(130)
    except (AssertionError,OSError,RuntimeError,subprocess.SubprocessError,ValueError) as exc:
        raise SystemExit('试用未完成，请检查本机验收环境。'+str(exc))
