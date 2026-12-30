"""Read the first correctly displayed frame from our private Xvfb framebuffer.
No HTML ready / seeked event is taken as evidence of a displayed frame.
"""
from patterns import *
from webdriver import Browser
import argparse,ctypes as ct,math,statistics

class Screen:
    def __init__(self):
        assert os.environ.get('TANG_PRIVATE_XVFB')=='1' and os.environ.get('DISPLAY','').startswith(':'),'Private Xvfb only'
        x=self.x=ct.CDLL('libX11.so.6')
        P=ct.c_void_p;I=ct.c_int;U=ct.c_ulong
        for name,ret,args in [
            ('XOpenDisplay',P,[P]),('XDefaultRootWindow',U,[P]),('XCloseDisplay',I,[P]),
            ('XGetImage',P,[P,U,I,I,I,I,U,I]),('XGetPixel',U,[P,I,I]),('XDestroyImage',I,[P])]:
            op=getattr(x,name)
            op.argtypes=args;op.restype=ret
        self.d=x.XOpenDisplay(None)
        assert self.d
        self.root=x.XDefaultRootWindow(self.d)
    def close(self):self.x.XCloseDisplay(self.d)
    def read(self,left,top,w,h,rotated):
        x=self.x
        frame=x.XGetImage(self.d,self.root,left if not rotated else left+w//3,top if rotated else top+h//3,
            1 if rotated else w,h if rotated else 1,0xffffffff,2)
        assert frame
        try:
            row=[x.XGetPixel(frame,0 if rotated else int((j+.5)*w/20),int((19.5-j)*h/20) if rotated else 0)&255 for j in range(20)]
            # Electron overlays its control bar on the bottom 2 guard
            # cells in portrait. Read all 16 bits and the two upper guards.
            return value(row,covered=rotated),row
        finally:x.XDestroyImage(frame)
    def latency(self,loc,target,rotated=False,timeout=2500):
        start,*bounds=loc
        while True:
            shown,row=self.read(*bounds,rotated)
            elapsed=round(time.time_ns()/1e6-start,1)
            if shown==target:return elapsed,None
            if elapsed>timeout:return None,dict(shown=shown,expected=target,pixels=row,location=bounds)
            time.sleep(.002)

class Native:
    def __init__(self,files):
        self.tmp=tempfile.TemporaryDirectory(dir='/tmp',prefix='tang-visible-')
        d=Path(self.tmp.name)
        with Service(d) as s:
            self.ids={p.stem:a['id'] for p,a in zip(files,load(s,files))}
        self.w=Browser(d,s.root)
        self.w.wait('!!document.querySelector("[data-app=library]:enabled")')
        self.pid=self.w.api('video.info')['pid']
        self.command='return ('+Path(__file__).with_name('card.js').read_text()+')(...arguments)'
    def call(self,key,ms):
        if key=='status':
            return self.w.js('return [fixtureCard.readyState,fixtureCard.currentTime,fixtureCard.videoWidth,fixtureCard.videoHeight,fixtureCard.error?.message]')
        return self.w.async_js(self.command,key,ms,self.ids[key])
    def close(self):
        self.w.quit_ui()
        self.w.close()
        until(lambda:not Path(f'/proc/{self.pid}/exe').exists(),timeout=12,delay=.25)
        self.tmp.cleanup()
def p95(a):
    return sorted(a)[math.ceil(len(a)*.95)-1] if a else None
def run(binary,keys,opens,seeks):
    screen=Screen()
    files=[folder()/(k+'.mp4') for k in keys]
    player=Native(files)
    errors=0
    try:
        for key in keys:
            for mode,tests in [('open',[(-1,0)]*opens),('seek',samples(key,seeks))]:
                elapsed=[]
                for at,expected in tests:
                    loc=player.call(key,at)
                    t,failed=screen.latency(loc,expected,key=='rotate')
                    if failed:
                        errors+=1
                        emit(binary=binary,mode=mode,case=key,at=at,status=player.call('status',0),**failed)
                        if errors>=4:raise AssertionError('Incorrect displayed frame')
                    else:elapsed.append(t)
                    if mode=='open' and at<0:
                        # Before the next open require a different, visible frame.
                        loc=player.call(key,420)
                        t,failed=screen.latency(loc,10,key=='rotate')
                        if failed:raise AssertionError((loc,failed,player.call('status',0)))
                emit(binary=binary,mode=mode,case=key,requested=len(tests),correct=len(elapsed),p95=p95(elapsed),ms=elapsed)
    finally:
        player.close()
        screen.close()
    assert errors==0
if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('binary',choices=('native',),nargs='?',default='native')
    p.add_argument('--opens',type=int,default=20)
    p.add_argument('--seeks',type=int,default=100)
    p.add_argument('--cases',nargs='+',choices=list(CASES),default=list(CASES))
    a=p.parse_args()
    run(a.binary,a.cases,a.opens,a.seeks)
