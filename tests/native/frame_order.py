"""OUT-03. Recover frame numbers directly from decoded luminance."""
from patterns import *
import math

def ramp(s,rate):
    path=s.folder/f'ramp-{rate:.3f}.mp4'
    data=b''.join(bytes([32+n*7])*(96*96)+bytes([128])*(96*48) for n in range(25))
    checked([FFMPEG,'-v','error','-nostdin','-f','rawvideo','-pix_fmt','yuv420p','-video_size','96x96','-framerate',
        '30000/1001' if rate!=25 else '25','-i','pipe:0','-f','lavfi','-i','anullsrc=r=48000:cl=stereo:d=1.4',
        '-c:v','libx264','-threads','2','-qp','0','-c:a','aac',path],input=data)
    a,=load(s,[path])
    assert a['duration']==1400,a
    def run(changes=None,split=0,raw=False,expect=None,**settings):
        f=film('逐帧检查',96,96,rate)
        options=dict(silent=True,length=1400)
        options.update(changes or {})
        if options.pop('cropLeft',0):options.update(crop=dict(left=13,right=0,top=0,bottom=0))
        i=item(f,a,**options)
        if split:
            length=i['length']
            i['length']=split
            item(f,a,split,length-split,silent=True,offset=split)
        result=export(s,f,**settings)
        engine=result['stats']['engine']
        if expect=='complex':assert engine not in ('ffmpeg','yuv'),engine
        elif expect:assert expect==engine,(expect,engine)
        y=ff('-i',result['path'],'-f','rawvideo','-pix_fmt','yuv420p','pipe:1')
        if raw:return y
        return [round((v-32)/7) for v in y[96*48::96*144]]
    return run

def test():
    with Service() as s:
        read=ramp(s,25)
        movie=list(range(25))
        padded=movie+10*[24]
        assert read()==padded
        assert read(dict(reverse=True))==padded[::-1]
        assert read(start=1200,end=1400)==5*[24]
        assert read(dict(freeze=True,offset=1240,length=200))==5*[24]
        emit(case='audio-longer',forward=35,reverse=35,freezeAndTail=10)
        frac=ramp(s,30000/1001)
        for got,want in [(frac(split=185,start=0,end=800),movie[:24]),(frac(start=202,end=502),movie[6:15]),
                    (frac(dict(speed=2,endSpeed=2,length=700),start=0,end=400),movie[:24:2])]:
            assert got==want,(got,want)
        emit(case='ntsc-split-speed',frames=45)
        total=0
        for fps in [24,25,30,50,60]:
            for reverse in (False,True):
                got=read(dict(length=1000,reverse=reverse),start=107,end=897,fps=fps,expect='ffmpeg')
                ticks=(107+k*1000/fps for k in range(math.ceil(790*fps/1000)))
                want=[math.floor((1000-t-.001 if reverse else t)/40+1e-7) for t in ticks]
                assert got==want,(fps,reverse,got,want)
                total+=len(got)
        got=read(dict(length=1000),split=187,fps=30,start=43,end=853,expect='yuv')
        assert got==[int((43+k*1000/30)//40) for k in range(25)],got
        read(dict(opacity=75),expect='complex')
        read(dict(intro='fade'),expect='complex')
        emit(case='global-time',pairs=10,frames=total+25)
        for w,h in [(96,98),(98,96)]:
            y=read(raw=True,width=w,height=h,start=800,end=840,expect='ffmpeg')
            line=[y[n*w+48 if h>w else 48*w+n] for n in range(98)]
            assert line[0]<24 and line[-1]<24 and min(line[1:-1])>150,line
        read(dict(cropLeft=13,flipX=True),end=160,expect='complex')
        wide=s.folder/'wide.mp4'
        ff('-f','lavfi','-i','color=black:size=640x360:rate=25:duration=1,drawbox=x=300:y=0:w=40:h=360:color=white:t=fill',
            '-c:v','libx264','-threads','2','-qp','0',wide)
        a,=load(s,[wide])
        f=film('居中竖屏',540,960,30)
        item(f,a,fit='cover')
        out=export(s,f)
        assert out['stats']['engine']=='ffmpeg'
        y=ff('-i',out['path'],'-frames:v','1','-pix_fmt','yuv420p','-f','rawvideo','pipe:1')
        span=[n for n,v in enumerate(y[480*540:481*540]) if v>125]
        assert span[0]+span[-1]==539 and 216<=span[0]<=217,span
        emit(case='letterbox-cover-fractional-crop',left=span[0],right=span[-1])
if __name__=='__main__':test()
