"""Read real, numbered frames on the isolated desktop. Test both directions."""
from pathlib import Path
from fractions import Fraction
import os
import tempfile
import time
from visible import Native, Screen
from patterns import checked, FFMPEG, codes, emit
from ui import X11


def files(d):
    out={}
    for rate in ['25','30','60','24000/1001','30000/1001','60000/1001','vfr']:
        path=Path(d)/('rate'+rate.replace('/','_')+'.mp4')
        variable=rate=='vfr'
        clock='50' if variable else rate
        count=int(4*Fraction(clock))
        raw=b''.join(bytes([255,0]+[255*((n+1)>>i&1) for i in range(16)]+[255,255])*12 for n in range(count))
        filt="select='eq(mod(n,4),0)+eq(mod(n,4),1)'," if variable else ''
        checked([FFMPEG,'-nostdin','-v','error','-f','rawvideo','-pix_fmt','gray','-video_size','20x12','-framerate',clock,
             '-i','pipe:0','-vf',filt+'scale=640:360:flags=neighbor,format=yuv420p','-fps_mode','passthrough',
             '-threads','2','-c:v','libx264','-crf','16','-g','14','-bf','3',path],input=raw)
        expected=[n for n in range(count) if not variable or n%4<=1]
        assert codes(path)==expected
        out[path]=expected
    return out


def run():
    assert __debug__ and os.environ.get('TANG_PRIVATE_XVFB')=='1' and os.environ.get('DISPLAY','').startswith(':')
    with tempfile.TemporaryDirectory(prefix='tang-frame-check-') as d:
        examples=files(d)
        player=Native(list(examples))
        screen,keyboard=Screen(),X11()
        try:
            w=player.w
            for path,expected in examples.items():
                loc=player.call(path.stem,-1)
                assert screen.latency(loc,0)[1] is None
                keyboard.focus()
                w.js("document.querySelector('.source-player').focus()")
                w.wait("document.activeElement.matches('.source-player')")
                steps=[]
                for index in [*range(1,56),*range(54,-1,-1)]:
                    when=time.time_ns()/1e6
                    keyboard.key('Right' if len(steps)<55 else 'Left')
                    elapsed,err=screen.latency((when,*loc[1:]),expected[index],timeout=5000)
                    ms=int(w.js("return document.querySelector('.source-position').value"))
                    assert not err,(path.name,index,ms,err,w.text()[-300:])
                    steps.append([index,ms,expected[index],elapsed])
                assert steps[-1][1]==0
                for _ in range(12):keyboard.key('Right')
                assert not screen.latency((time.time_ns()/1e6,*loc[1:]),expected[12],timeout=5000)[1]
                emit(case=path.stem,forward=55,back=55,burst=12,first=steps[0][:3],
                     at50=steps[49][:3],at55=steps[54][:3],last=steps[-1][:3],wrong=0)
        finally:
            keyboard.close()
            screen.close()
            player.close()


if __name__=='__main__':run()
