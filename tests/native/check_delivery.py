"""Independently decode the published ten-source fixture without running tangd.
Inspect every output frame's corner and one second of tone in each slot.
"""
from harness import *
from version_data import VERSION
import argparse
from array import array
import re

COLORS = ['ff3131','3155ff','3add4e','f9d23d','884ca3','49cbde','fd8f43','254750','cfd6e8','af395b']


def sample_yuv(data):
    assert len(data)%6==0
    return [(data[i],data[i+4],data[i+5]) for i in range(0,len(data),6)]


def palette():
    # The second four seconds of each original used ffmpeg's negate filter.
    for n,color in enumerate(COLORS):
        raw=ff('-f','lavfi','-i',f'color=c=0x{color}:s=16x16:r=1',
               '-vf',"negate=enable='gte(t,1)',scale=2:2:flags=area",'-frames:v','2','-threads','1',
               '-pix_fmt','yuv420p','-f','rawvideo','-')
        for i,v in enumerate(sample_yuv(raw)):
            yield (n,i),v


def run(sheet):
    meta=json.loads(sheet.read_text())
    assert meta['revision']==2 and meta['version']==VERSION
    assert sheet.name==Path(meta['file']).stem+'.sources.json' and Path(meta['file']).name==meta['file']
    video=sheet.parent/meta['file']
    assert meta['sha256']==sha(video) and video.stat().st_size==meta['bytes']
    verify=meta['verification']
    rows=sorted(meta['clips'],key=lambda c:c['startMs'])
    assert verify['fullDecode'] and verify['frameIndexBase']==0
    assert {row['source']['asset'] for row in rows}==set(verify['visibleAssets'])==set(verify['requiredIds'])
    assert len(rows)==len(set(verify['requiredIds']))==len({row['source']['sha256'] for row in rows})==10
    v,a=frames(video)
    assert (v['codec_name'],v['width'],v['height'],v['avg_frame_rate'],int(v['nb_read_frames']))==('h264',1080,1920,'30/1',900)
    assert a['codec_name']=='aac' and float(v['duration'])==30 and abs(30-float(a['duration']))<=1/30
    raw=ff('-xerror','-i',video,'-map','0:v:0','-vf','crop=32:32:32:32,scale=2:2:flags=area',
           '-fps_mode','passthrough','-pix_fmt','yuv420p','-threads','1','-f','rawvideo','-')
    samples=sample_yuv(raw)
    assert len(samples)==900
    pcm=array('h',ff('-xerror','-i',video,'-map','0:a:0','-ac','1','-ar','48000','-f','s16le','-'))
    assert abs(len(pcm)-48000*30)<=1600
    colors=dict(palette())
    seen=set()
    for pos,row in enumerate(rows):
        n=int(re.fullmatch(r'scenes-(\d)(?:\.mp4)?',row['source']['title'])[1])
        assert row['visible'] and row['firstVisibleFrame']==90*pos
        assert row['durationMs']==3000 and row['startMs']==pos*3000
        assert row['sourceInMs']>=0 and row['sourceOutMs']<=8000
        assert row['sourceOutMs']-row['sourceInMs']==3000
        scene=int(row['sourceInMs']>=4000)
        assert scene or row['sourceOutMs']<=4000
        errors=[]
        for frame in samples[pos*90:(pos+1)*90]:
            distance=lambda k:max(abs(a-b) for a,b in zip(colors[k],frame))
            key=min(colors,key=distance)
            assert key==(n,scene) and distance(key)<=8,(pos,key,(n,scene),distance(key),frame,colors[n,scene])
            errors.append(distance(key))
        start=(pos*3+1)*48000
        center=pcm[start:start+48000]
        assert max(center)>256
        hz=sum(a<=0<b for a,b in zip(center,center[1:]))
        assert abs(hz-(220+30*n))<=2,(pos,hz,220+30*n)
        emit(slot=pos+1,source=n,scene=scene+1,firstFrame=pos*90,frames=len(errors),maxYuvDelta=max(errors),
             toneHz=hz,expectedHz=220+30*n)
        seen.add(n)
    assert seen==set(range(10))
    emit(sha256=meta['sha256'],size=meta['bytes'],required=len(rows),observed=len(seen),
         frames=len(samples),audioSlots=10,video=v,audio=a)


if __name__=='__main__':
    if not __debug__:
        raise SystemExit('不能禁用校验断言')
    p=argparse.ArgumentParser()
    p.add_argument('sheet',type=Path)
    run(p.parse_args().sheet)
