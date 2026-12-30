"""One-way OTIO, frame offsets, AV channels, warnings and safe publication."""
from patterns import Service, fixture, item, film, load, emit, sha
from urllib.parse import urlparse, unquote
from pathlib import Path
import json, sys

def project(s):
    files=[fixture(s.folder,n,640,360,duration=6) for n in range(2)]
    files[1]=files[1].rename(s.folder/'山 海#2(夏).mp4')
    a,b=load(s,files)
    f=film('剪辑交接')
    f['markers']=[dict(at=t,name=m) for t,m in [(800,'开头'),(3600,'回到海边')]]
    for t,n in zip(f['tracks'],['主视频','叠加','字幕','旁白','配乐']):t['name']=n
    item(f,a,0,2000,offset=400)
    item(f,b,2400,2800,offset=1200)
    item(f,b,800,1200,track=1,offset=2600,silent=True)
    item(f,a,2000,1200,track=3,kind='audio',offset=800)
    item(f,None,480,1450,track=2,text='第一行\n第二行',textRole='subtitle')
    item(f,None,2800,2200,track=2,text='海边',textRole='subtitle')
    item(f,None,0,400,track=2,text='标题不应写入字幕',textRole='title')
    return s('studio.create',dict(film=f)),a,b

def validate(path):
    otio=json.loads((path/'timeline.otio').read_text())
    sources=json.loads((path/'sources.json').read_text())
    srt=(path/'subtitles.srt').read_text()
    assert srt=='1\n00:00:00,480 --> 00:00:01,930\n第一行\n第二行\n\n2\n00:00:02,800 --> 00:00:05,000\n海边\n\n',srt
    assert '标题或普通文字' in (path/'交接说明.txt').read_text()
    stack=otio['tracks']
    assert [m['marked_range']['start_time']['value'] for m in stack['markers']]==[20,90]
    assert len(stack['children'])==4
    actual=[]
    for t in stack['children']:
        frames=0
        track=[]
        for clip in t['children']:
            r=clip['source_range']
            dur=int(r['duration']['value'])
            if clip['OTIO_SCHEMA'].startswith('Clip.'):
                ref=clip['media_references'][clip['active_media_reference_key']]
                local=Path(ref['target_url'])
                assert local.is_absolute() and str(local)==unquote(urlparse(sources['media'][clip['metadata']['tang']['asset']]['url']).path)
                assert local.is_file() and sha(local)==ref['metadata']['tang']['sha256']
                assert str(local)==sources['media'][clip['metadata']['tang']['asset']]['path']
                track.append((frames,int(r['start_time']['value']),dur))
            frames+=dur
        assert frames==130
        actual.append((t['kind'],track))
    cuts=[(0,10,50),(60,30,70)]
    assert actual==[('Video',cuts),('Video',[(20,65,30)]),('Audio',cuts),('Audio',[(50,20,30)])],actual
    emit(case='otio',frames=130,markers=[20,90],tracks=actual,subtitles=2,references=2)
def run(s):
    f,a,b=project(s)
    k=dict(id=f['id'],revision=f['revision'])
    inspect=s('studio.exchange',dict(k,op='inspect'))
    assert inspect['linked']==4 and inspect['warnings']==2 and inspect['captions']==2,inspect
    op=dict(k,op='export')
    s('studio.exchange',dict(op,folder=s.root/'projects'),fail=True)
    result=s('studio.exchange',op)
    path=Path(result['path'])
    assert path.parent==s.root/'exports'
    validate(path)
    from kdenlive_check import project as inspect_kdenlive
    inspect_kdenlive(path/'timeline.kdenlive')
    other=s('studio.exchange',op)
    assert other['path']!=str(path) and sha(Path(other['path'])/'timeline.otio')==sha(path/'timeline.otio')
    alt=s.folder/'second'
    alt.mkdir()
    copy=s('studio.exchange',dict(op,folder=alt))
    assert Path(copy['path']).parent==alt
    f['items'][0].update(speed=1.5,endSpeed=2,reverse=True)
    f['items'][1]['mask']['type']='circle'
    f['items'][1]['grade']['contrast']=15
    f['items'][2].update(freeze=True,silent=True)
    s('studio.save',dict(film=f))
    assert '更新' in s('studio.exchange',op,fail=True)
    changed=s('studio.exchange',dict(op,revision=2))
    q=Path(changed['path'])
    reasons=(q/'交接说明.txt').read_text()
    assert all(v in reasons for v in ['变速','倒放','定格','蒙版','调色','空位']),reasons
    track=json.loads((q/'timeline.otio').read_text())['tracks']['children'][0]
    assert track['children'][0]['OTIO_SCHEMA']=='Gap.1' and track['children'][0]['source_range']['duration']['value']==60
    assert track['children'][1]['source_range']['duration']['value']==70
    assert s('studio.open',k)['revision']==2
    emit(case='limits',oldRevisionBlocked=True,external=True,newPathOnConflict=True,issues=changed['warnings'],gap=60,frames=130)
    return path

if __name__=='__main__':
    if len(sys.argv)==2:
        directory=Path(sys.argv[1]).resolve()
        directory.mkdir()
        with Service(directory) as s:
            location=run(s)
            (directory/'location').write_text(str(location))
    else:
        with Service() as s:run(s)
