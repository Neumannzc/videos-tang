"""Test production window cleanup on a private Xvfb display.

Use real processes, production CLI connections and the normal Ctrl+Q path.
Signals target only test processes created inside this temporary profile.
"""
from contextlib import contextmanager
import json
import multiprocessing
import os
from pathlib import Path
import re
import select
import signal
import socket
import subprocess
import tempfile
import time

from harness import BIN, isolated, emit, sha, until
from ui import X11
from webdriver import Browser


def hold_driver(folder,channel):
    # Interrupt a live test after WebKit is listening, before opening a window.
    class WaitingBrowser(Browser):
        def wait_for_driver(self):
            super().wait_for_driver()
            channel.send(self.proc.pid)
            channel.recv()
    WaitingBrowser(folder)


def interrupted_driver(folder):
    ctx=multiprocessing.get_context('spawn')
    parent,child=ctx.Pipe()
    runner=ctx.Process(target=hold_driver,args=(folder,child))
    with parent,child:
        runner.start()
        child.close()
        try:
            assert parent.poll(15),'WebKit driver did not start'
            fd=os.pidfd_open(parent.recv())
            try:
                # A pidfd refers to this exact driver even if its PID is reused.
                assert not select.select([fd],[],[],0)[0]
                runner.terminate()
                runner.join(5)
                assert runner.exitcode==-signal.SIGTERM
                if not select.select([fd],[],[],5)[0]:
                    signal.pidfd_send_signal(fd,signal.SIGTERM)
                    raise AssertionError('WebKit driver survived its test runner')
                emit(interruptedRunner=True,driverExited=True)
            finally:
                os.close(fd)
        finally:
            if runner.is_alive():runner.kill()
            runner.join(5)
            runner.close()


def exercise(folder):
    env=isolated(folder)
    for k in ('DISPLAY','XAUTHORITY','GDK_BACKEND','XDG_SESSION_TYPE','WEBKIT_DISABLE_DMABUF_RENDERER',
              'LIBGL_ALWAYS_SOFTWARE','PULSE_SERVER'):
        if k in os.environ:
            env[k]=os.environ[k]
    env.update(GSETTINGS_BACKEND='memory',TANG_IDLE_SECONDS='45',
               DBUS_SESSION_BUS_ADDRESS='unix:path='+str(folder/'no-session'))
    runtime=Path(env['XDG_RUNTIME_DIR'])/f'tang-{os.geteuid()}'
    runtime.mkdir(mode=0o700)
    root=folder/'workspace'
    desktop=BIN/'tang-video'
    tool=BIN/'tang-video-cli'
    def cli(*args):
        response=json.loads(subprocess.check_output([tool,'-w',root,*args],env=env,timeout=30))
        assert response['ok']
        return response['result']
    engine=cli('--init','info')
    pid=engine['pid']
    editor=X11()
    assert not editor.windows()
    media=lambda:[p for p in runtime.glob('m-*.sock') if p.is_socket() and not p.is_symlink()]
    # These are not disposable socket entries, even though their names look similar.
    sentinel=runtime/('m-2147483647-'+'1'*32+'.sock')
    sentinel.write_bytes(b'keep')
    other=runtime/'unrelated.sock'
    unrelated=socket.socket(socket.AF_UNIX,socket.SOCK_STREAM)
    unrelated.bind(str(other))
    link=runtime/('m-2147483647-'+'2'*32+'.sock')
    link.symlink_to(other.name)
    initial=other.lstat().st_ino

    @contextmanager
    def open_window():
        before=set(editor.windows())
        process=subprocess.Popen([desktop,'-w',root],env=env,stdin=subprocess.DEVNULL)
        try:
            def ready():
                assert process.poll() is None
                return next((k for k,v in editor.windows().items() if k not in before and '棠剪 · 视频工作台' in v),None)
            window=until(ready,timeout=25)
            own,=[p for p in media() if p.name.startswith(f'm-{process.pid}-')]
            assert re.fullmatch(r'm-\d+-[a-f0-9]{32}\.sock',own.name)
            assert cli('info')['pid']==pid
            # No driver on this path. Wait for the renderer to attach its
            # shortcut handler before using a normal close.
            time.sleep(2.8)
            yield process,window,own
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=6)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=6)

    def normal(handle):
        proc,window,entry=handle
        assert proc.poll() is None
        for _ in range(4):
            editor.focus(window)
            editor.key('Control_L','q')
            try:
                assert proc.wait(timeout=3)==0
                break
            except subprocess.TimeoutExpired:
                continue
        assert proc.poll()==0 and not entry.exists()

    try:
        with open_window() as first:
            live=first[2]
            identity=live.stat().st_ino
            with open_window() as second:
                assert set(media())=={live,second[2]}
                normal(second)
            assert media()==[live] and live.stat().st_ino==identity
            with open_window() as third:
                proc,_,stale=third
                assert set(media())=={live,stale}
                proc.kill()
                assert proc.wait(timeout=10)==-signal.SIGKILL
                assert stale.is_socket() and cli('info')['pid']==pid
            with open_window() as fourth:
                assert not stale.exists() and set(media())=={live,fourth[2]}
                assert live.stat().st_ino==identity and first[0].poll() is None
                normal(fourth)
            normal(first)
        assert not media() and cli('info')['pid']==pid
        with open_window() as last:
            # A replacement at the same name must not be removed on exit.
            p,window,entry=last
            substitute=runtime/'replacement.txt'
            substitute.write_bytes(b'new occupant')
            substitute.replace(entry)
            editor.focus(window)
            editor.key('Control_L','q')
            assert p.wait(timeout=10)==0 and entry.read_bytes()==b'new occupant'
        assert not media()
        assert sentinel.read_bytes()==b'keep' and link.is_symlink() and other.lstat().st_ino==initial
        assert cli('info')['pid']==pid
        assert cli('shutdown')['stopped']
        until(lambda:not Path(f'/proc/{pid}/exe').exists(),timeout=15)
        assert [p for p in runtime.iterdir() if p.is_socket() and not p.is_symlink()]==[other]
        emit(binary=sha(desktop),engine=sha(BIN/'tangd'),normal=4,killed=1,overlap=2,
             activePreserved=True,unrelatedPreserved=True,replacementPreserved=True,
             staleAfterRestart=0,mediaAfterClose=0,singleEngine=True,cleanShutdown=True)
    finally:
        editor.close()
        unrelated.close()


if __name__=='__main__':
    if not __debug__:raise SystemExit('需要开启断言')
    assert os.environ.get('TANG_PRIVATE_XVFB')=='1' and os.environ.get('TANG_TEST_PULSE')=='1'
    assert os.environ['PULSE_SERVER'].startswith('unix:/tmp/tang-sound-')
    with tempfile.TemporaryDirectory(prefix='tang-life-',dir='/tmp') as folder:
        interrupted_driver(Path(folder)/'driver')
        exercise(Path(folder))
