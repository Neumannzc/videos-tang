"""Compare the native project and a Kdenlive Save As against the same edit."""
import json,sys
from pathlib import Path
from xml.etree import ElementTree as ET

def project(path,strict=True):
    root=ET.parse(path).getroot()
    by_id={p.get('id'):p for p in root}
    profile=root.find('profile')
    fps=int(profile.get('frame_rate_num'))/int(profile.get('frame_rate_den'))
    assert fps==25 and profile.get('width')=='640' and profile.get('height')=='360'
    def frame(v):
        if ':' not in v:return int(v)
        h,m,t=v.split(':')
        return round((int(h)*3600+int(m)*60+float(t))*fps)
    def field(node,k):
        return node.findtext(f'property[@name="{k}"]')
    tracks={}
    marks={}
    span=None
    for track in root.findall('tractor'):
        markers=field(track,'kdenlive:sequenceproperties.guides') or field(track,'kdenlive:markers')
        if field(track,'kdenlive:maxduration'):
            span=int(field(track,'kdenlive:maxduration'))
        if markers:marks={m['comment']:m['pos'] for m in json.loads(markers)}
        name=field(track,'kdenlive:track_name')
        if not name:continue
        lane=[]
        cursor=0
        for entry in by_id[track.find('track').get('producer')]:
            if entry.tag=='blank':cursor+=frame(entry.get('length'))
            if entry.tag!='entry':continue
            left=frame(entry.get('in','0'))
            length=frame(entry.get('out'))-left+1
            file=Path(field(by_id[entry.get('producer')],'resource'))
            if not file.is_absolute():file=path.parent/file
            assert file.is_file(),file
            lane.append([cursor,left,length,1 if '测试镜头' in file.name else 2])
            cursor+=length
        tracks[name]=lane
    main=[[0,10,50,1],[60,30,70,2]]
    expected={'主视频':main,'叠加':[[20,65,30,2]],'主视频 · 原声':main,'旁白':[[50,20,30,1]]}
    assert marks=={'开头':20,'回到海边':90},marks
    assert set(tracks)==set(expected),tracks
    errors=sum(x!=y for key in expected for x,y in zip(expected[key],tracks[key],strict=True))
    print(json.dumps(dict(file=path.name,frames=span,wrapperLastFrame=frame(root.findall('tractor')[-1].get('out')),
        markers=marks,tracks=tracks,errors=errors),ensure_ascii=False))
    if strict:
        assert not errors and span==130
        assert max(left+length for row in tracks.values() for left,_,length,_ in row)==span
    return tracks

def rendered(path):
    """Validate encoded output from the Kdenlive GUI, including the track overlap."""
    import array,hashlib,math,subprocess
    cmd=['ffmpeg','-v','error','-xerror','-i',str(path)]
    v=subprocess.check_output(cmd+['-an','-vf','crop=36:34:2:2,scale=1:1,format=rgb24',
        '-fps_mode','passthrough','-pix_fmt','rgb24','-f','rawvideo','-'])
    assert len(v)==130*3,len(v)
    colors=[]
    for i in range(130):
        r,g,b=v[i*3:i*3+3]
        colors.append('R' if r>200 and b<85 else 'B' if b>200 and r<85 else 'K' if max(r,g,b)<12 else '?')
    assert ''.join(colors)=='R'*20+'B'*30+'K'*10+'B'*70,colors
    a=array.array('f',subprocess.check_output(cmd+['-vn','-ac','1','-ar','48000','-f','f32le','-']))
    assert abs(len(a)-249600)<=1024,len(a)
    levels=[math.sqrt(sum(x*x for x in a[i:i+1920])/1920) for i in range(0,249600,1920)]
    assert min(levels)>.04 and all((v>.11)==(60<=i<80) for i,v in enumerate(levels)),levels
    probe=json.loads(subprocess.check_output(['ffprobe','-v','error','-show_streams','-of','json',path]))
    video=next(s for s in probe['streams'] if s['codec_type']=='video')
    assert video['avg_frame_rate']=='25/1' and abs(float(video['duration'])-5.2)<.001
    print(json.dumps(dict(file=path.name,sha256=hashlib.sha256(path.read_bytes()).hexdigest(),frames=130,
        fps=25,seconds=5.2,allFramesVerified=True,picture={'red':[[0,19]],'blue':[[20,49],[60,129]],
        'gap':[[50,59]]},minRms=round(min(levels),4),overlaidAudio=[[60,79]],samples48k=len(a))))

if __name__=='__main__':
    for source in sys.argv[1:]:
        p=Path(source)
        if p.suffix=='.mp4':rendered(p)
        else:project(p)
