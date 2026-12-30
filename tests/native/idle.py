"""Check the production default idle limit in a temporary workspace."""
from harness import *
def run():
    with tempfile.TemporaryDirectory(prefix='tang-idle-',dir='/tmp') as td:
        folder=Path(td)
        env=isolated(folder)
        env.pop('TANG_IDLE_SECONDS',None)
        cmd=[BIN/'tang-video-cli','-w',folder/'work']
        def launch(*args):return json.loads(checked(cmd+list(args)+['info'],env=env))['result']
        first=launch('--init')
        exe=Path('/proc',str(first['pid']),'exe')
        then=time.monotonic()
        assert exe.exists()
        until(lambda:not exe.exists(),timeout=74,delay=.18)
        seconds=round(time.monotonic()-then,2)
        assert 59.5<=seconds<=65,seconds
        again=launch()
        assert first['pid']!=again['pid'] and first['workspace']==again['workspace']
        checked(cmd+['shutdown'],env=env)
        until(lambda:not Path('/proc',str(again['pid']),'exe').exists(),timeout=10)
        emit(idleSeconds=seconds,reopened=True)
if __name__=='__main__':run()
