"""Drive Rust effects and mix from real TypeScript editor decisions."""
from studio import *
def run():
    with Service() as s:
        files=[s.folder/(n+'.mp4') for n in ['红','蓝','拼接']]
        for i,c in enumerate(['red','blue']):
            ff('-f','lavfi','-i',f'color={c}:s=320x180:r=25:d=2','-c:v','libx264','-threads','2',files[i])
        ff('-i',files[0],'-i',files[1],'-f','lavfi','-i','sine=frequency=500:sample_rate=48000:duration=2',
            '-filter_complex','[0:v]trim=end=1,setpts=PTS-STARTPTS[a];[1:v]trim=end=1,setpts=PTS-STARTPTS[b];[a][b]concat=n=2:v=1:a=0[out]',
            '-map','[out]','-map','2:a','-c:v','libx264','-threads','2','-c:a','aac',files[2])
        wav=s.folder/'恒定振幅.wav'
        ff('-f','lavfi','-i','aevalsrc=0.2:s=48000:d=2','-c:a','pcm_s16le',wav)
        items=load(s,[wav,*files])
        js=json.loads(checked(['node','tests/native/edit-frames.mjs'],input=encode(items).encode()))
        for case in js['cases']:
            a=case['original'];b=case['edited']
            if case['name']=='pcm':
                x=sound(s,a,0,2000)[0]
                y=sound(s,b,0,2000)[0]
                diff=max(abs(v-w) for v,w in zip(x,y))
                assert x[96000]>.1 and len(x)==len(y)==192000 and diff<1e-5,diff
                emit(case='pcm',samples=len(x),peakDelta=diff)
                continue
            def decode(f):
                r=export(s,f)
                assert r['stats']['frames']==70
                return ff('-i',r['path'],'-map','0:v','-pix_fmt','yuv420p','-f','rawvideo','-')
            x,y=decode(a),decode(b)
            assert len(x)==len(y)==70*128*144
            different=sum(c!=d for c,d in zip(x,y))
            diff=max(abs(c-d) for c,d in zip(x,y)) if different else 0
            assert diff<=1,(case['name'],different,diff)
            emit(case=case['name'],frames=70,changed=different,maxDifference=diff)
        r=export(s,js['overlap'])
        p=r['path']
        v,a=frames(p)
        assert abs(float(a['duration'])-1.6)<.04 and v['nb_read_frames']=='40'
        red,green,blue=pixel(p,.8)
        assert 105<red<150 and green<15 and 105<blue<150,(red,green,blue)
        emit(case='dynamic-overlap',frames=40,color=[red,green,blue],duration=a['duration'])
if __name__=='__main__':run()
