"""Deterministic timecode test cards, with one audible click at each marked cut."""
from harness import *
import struct,math,bisect,random
from array import array
from uuid import uuid4

CASES={
 'long':(640,360,720,50),
 'vfr':(1280,720,14,50),
 'gop':(1280,720,26,500),
 'rotate':(1280,720,16,50),
 'uhd':(3840,2160,12,35),
}
def folder():
    return Path(os.environ.get('TANG_PATTERN_DIR',ROOT/'.build/native/patterns'))
def make(key):
    d=folder()
    d.mkdir(exist_ok=True,parents=True)
    dest=d/(key+'.mp4')
    width,height,seconds,gop=CASES[key]
    path=d/(key+'-source.mp4') if key=='rotate' else dest
    # A reversible pattern so that a rotated or stale frame cannot pass.
    # Every 25th input frame (time an integer second) is an audio sync point.
    raw=b''.join((bytes([255,0]+[255*((n+1)>>i&1) for i in range(16)]+[255,255]))*12 for n in range(seconds*25))
    scale=f'scale={width}:{height}:flags=neighbor,format=yuv420p'
    if key=='vfr':
        scale="select='eq(mod(n,25),0)+lt(mod(n,50),20)+eq(mod(n,3),0)',"+scale
    cmd=[FFMPEG,'-nostdin','-y','-v','error','-f','rawvideo','-pix_fmt','gray','-video_size','20x12','-framerate','25','-i','pipe:0',
        '-f','lavfi','-i',f'aevalsrc=if(lt(mod(t\\,1)\\,0.025)\\,sin(2*PI*1000*t)*0.4\\,0):s=48000:d={seconds}',
        '-map','0:v','-map','1:a','-filter_threads','2','-vf',scale,'-c:a','aac','-b:a','96k','-fps_mode','vfr','-c:v','libx264','-g',str(gop),
        '-keyint_min',str(gop),'-sc_threshold','0','-crf','16','-threads','4','-preset','veryfast','-pix_fmt','yuv420p','-movflags','faststart',path]
    checked(cmd,input=raw)
    if key=='rotate':
        ff('-display_rotation','90','-i',path,'-c','copy',dest)
        path.unlink()
    pts=stamps(key)
    assert len(pts)>125 and pts[0]==0 and pts[-1]<seconds*1000
    emit(case=key,frames=len(pts),seconds=seconds,size=dest.stat().st_size,gop=gop,sha256=sha(dest))
    return dest
def stamps(key):
    # Packet presentation timestamps are in display order after sorting.
    return sorted(round(float(a)*1000) for a in checked([FFPROBE,'-v','error','-select_streams','v:0','-show_entries',
        'packet=pts_time','-of','csv=p=0',folder()/(key+'.mp4')]).decode().splitlines() if a)
def value(seq,covered=False):
    if len(seq)!=20:return -1
    b=[int(x>130) for x in seq]
    if (not covered and b[:2]!=[1,0]) or b[-2:]!=[1,1]:return -1
    return sum(v<<i for i,v in enumerate(b[2:18]))-1
def codes(file,rotated=False):
    vf='transpose=clock,' if rotated else ''
    raw=ff('-threads','2','-i',file,'-map','0:v','-vf',vf+'scale=20:2:flags=neighbor,format=gray','-fps_mode','passthrough','-an','-f','rawvideo','pipe:1')
    assert len(raw)%40==0
    return [value(raw[k:k+20]) for k in range(0,len(raw),40)]
def pulses(file):
    data=array('f',ff('-i',file,'-map','0:a','-ac','1','-ar','48000','-f','f32le','pipe:1'))
    out=[]
    for i,v in enumerate(data):
        if abs(v)>.15 and (not out or i-out[-1]>4800):out.append(i)
    return [round(i/48,3) for i in out]
def expected(pts,ms):
    return pts[max(0,bisect.bisect_right(pts,ms+1e-5)-1)]//40
def samples(key,n=100):
    pts=stamps(key)
    # Position strictly inside distinct existing display intervals.
    rng=random.Random('2026-tang-'+key)
    return [(a+14,a//40) for a in rng.sample(pts[1:-1],n)]

def uid():return uuid4().hex
def film(name='时间线',width=640,height=360,fps=25):
    tracks=[dict(id=uid(),kind=k,name=k,hidden=False,locked=False,muted=False,gain=100) for k in ['video','video','text','audio','audio']]
    return dict(schema=1,id=uid(),name=name,revision=0,created=0,updated=0,width=width,height=height,fps=fps,
                background='#000000',tracks=tracks,items=[],markers=[],note='')
def item(f,a=None,start=0,length=1000,track=0,**opts):
    it=dict(id=uid(),track=f['tracks'][track]['id'],kind='text',name='文字',start=start,length=length,offset=0,
        speed=1,endSpeed=1,reverse=False,freeze=False,silent=False,duck=False,fadeIn=0,fadeOut=0,fit='contain',
        flipX=False,flipY=False,backdrop=False,crop=dict(top=0,right=0,bottom=0,left=0),
        mask=dict(type='none',cx=50,cy=50,w=60,h=60,invert=False,soft=0,points=[[10,10],[90,10],[90,90],[10,90]]),
        grade=dict(light=0,contrast=0,saturation=100,warmth=0,hue=0,shadows=0,highlights=0,blur=0),keys=[],
        x=0,y=0,angle=0,scale=100,opacity=100,gain=100,intro='cut',introMs=450,outro='cut',outroMs=450,
        text='',style=dict(size=5,font='sans',color='#ffffff',edge='#111827',stroke=5,background='#07101f',box=0,bold=True,italic=False,align='center',shadow=True))
    if a:it.update(asset=a['id'],sha=a['sha'],kind='video' if a['width'] else 'audio',name=a['title'])
    it.update(opts)
    f['items'].append(it)
    return it
def load(s,files):
    jobs=s('import_assets',dict(files=files),True)
    data={x['id']:x for x in s('snapshot')['lib']['assets']}
    return [data[j['asset']] for j in jobs]
def export(s,f,**opts):
    x=s('create_rough_cut',dict(film=f))
    return s('export_film',dict(id=x['id'],revision=x['revision'],settings={'device':'cpu',**opts}),True)
if __name__=='__main__':
    for k in CASES:
        make(k)
