"""Check decoded SDR levels across full/limited and mixed input ranges.

Run with --record-only solely to characterize a known-bad historical package.
Mandatory acceptance runs always check the output.
"""
import argparse
from harness import BIN, FFMPEG, FFPROBE, Service, checked, emit, ff, json, sha
from patterns import export, film, item, load

BARS=[0,8,16,40,64,96,128,160,192,220,235,247,255]
W=16*len(BARS)
H=96
FRAMES=10


def source(s,full):
    path=s.folder/('full.mp4' if full else 'limited.mp4')
    values=BARS if full else [round(16+219*x/255) for x in BARS]
    pixels=bytes(v for v in values for _ in range(16))*H+bytes([128])*(W*H//2)
    checked([FFMPEG,'-v','error','-nostdin','-f','rawvideo','-pix_fmt','yuv420p',
             '-video_size',f'{W}x{H}','-framerate','25','-color_range','pc' if full else 'tv',
             '-i','pipe:0','-color_range','pc' if full else 'tv',
             '-c:v','libx264','-threads','2','-qp','0',path],input=pixels*FRAMES)
    return path


def levels(file,scale,n):
    meta=json.loads(checked([FFPROBE,'-v','error','-select_streams','v:0','-show_entries',
                             'stream=color_range,width,height','-of','json',file]))['streams'][0]
    w=meta['width']
    h=meta['height']
    assert (w,h)==(round(W*scale),round(H*scale))
    # Force the decoder to honor the file's actual range metadata, just as
    # it would for a display. Measure the middle 50% of every neutral bar.
    gray=ff('-i',file,'-vf','scale=iw:ih:out_range=pc,format=gray','-f','rawvideo','-')
    assert len(gray)==w*h*n*FRAMES
    rows=[]
    for i in range(n*FRAMES):
        off=(i*h+h//2)*w
        row=[]
        for x in range(len(BARS)):
            lo=off+round((x*16+4)*scale)
            hi=off+round((x*16+12)*scale)
            row.append(round(sum(gray[lo:hi])/(hi-lo),2))
        rows.append(row)
    return rows,meta.get('color_range','unknown')


def check(strict=True):
    with Service() as s:
        sources=[source(s,True),source(s,False)]
        def diff(row):
            return max(abs(a-b) for a,b in zip(row,BARS))
        for i,path in enumerate(sources):
            rows,tag=levels(path,1,1)
            assert (tag=='pc')==(i==0) and max(map(diff,rows))<=2,(tag,rows[0])
        assets=load(s,sources)
        errors=[]
        for order,scale,blend in [([0],1,False),([1],1,False),([0,1],1,False),([1,0],2,False),([0,1],1,True)]:
            f=film('灰阶拼接',W*scale,H*scale)
            for i,index in enumerate(order):
                item(f,assets[index],start=i*400,length=400,silent=True,opacity=99.9 if blend else 100)
            result=export(s,f)
            engine=result['stats']['engine']
            assert (engine not in ('ffmpeg','yuv')) if blend else (engine==('ffmpeg' if len(order)==1 else 'yuv')),engine
            rows,tag=levels(result['path'],scale,len(order))
            worst=max(map(diff,rows))
            emit(engine=engine,binary=sha(BIN/'tangd'),ranges=['full' if k==0 else 'limited' for k in order],scale=scale,
                 frames=len(rows),tag=tag,expected=BARS,samples=rows[::FRAMES],maxError=round(worst,2))
            errors.append(worst)
        if strict:assert max(errors)<=4,errors


if __name__=='__main__':
    if not __debug__:raise SystemExit('请保持断言启用')
    parser=argparse.ArgumentParser()
    parser.add_argument('--record-only',action='store_true')
    check(not parser.parse_args().record_only)
