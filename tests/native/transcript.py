"""Reorder spoken takes. Assert timing, re-open and the rendered samples."""
from patterns import Service, ff, emit, fixture, sha, load, array

def speech(s):
    path=s.folder/'口述样带.mp4'
    wave='aevalsrc=if(between(mod(t\\,2)\\,0.4\\,1.4)\\,0.5*sin(2*PI*(400+200*floor(t/2))*t)\\,0):s=48000:d=6'
    ff('-f','lavfi','-i','color=red:s=320x180:r=25:d=2[r];color=green:s=320x180:r=25:d=2[g];color=blue:s=320x180:r=25:d=2[b];[r][g][b]concat=n=3',
       '-f','lavfi','-i',wave,'-c:v','libx264','-threads','2','-c:a','aac',path)
    cues=[dict(start=400+2000*i,end=1400+2000*i,text=t) for i,t in enumerate(['春天 海边','雨后的青山','秋天 海边'])]
    return path,cues

def sample(path,at):
    args=['-ss',str(at),'-i',path]
    r,g,b=ff(*args,'-an','-frames:v',1,'-vf','crop=40:40:0:0,scale=1:1','-pix_fmt','rgb24','-f','rawvideo','-')
    signal=array('f',ff(*args,'-vn','-t','0.2','-ac','1','-ar','48000','-f','f32le','-'))
    freq=round(sum(x<=0<y for x,y in zip(signal,signal[1:]))*48000/len(signal))
    return ('red' if r>max(g,b) else 'blue' if b>max(r,g) else 'green'),freq

def check(s):
    path,cues=speech(s)
    audio=s.folder/'一段访谈.wav'
    ff('-i',path,'-vn','-c:a','pcm_s16le',audio)
    v,b,no=load(s,[path,audio,fixture(s.folder,audio=False)])
    def request(op,asset=v,fail=False,**args):
        return s('studio.transcript',dict(dict(op=op,id=asset['id'],sha=asset['sha']),**args),fail=fail)
    blank=dict(cues=[],order=[],pauses=[])
    assert '音轨' in request('scan',no,True)
    errors=[blank,dict(cues=cues,order=[1,1],pauses=[]),dict(cues=cues,order=[-1],pauses=[]),dict(cues=cues,order=[],pauses=[]),
            dict(cues=list(reversed(cues)),order=[1],pauses=[]),dict(blank,sha='0'*64),dict(blank,pauses=[dict(start=0,end=6000)])]
    for args in errors:request('create',fail=True,**args)
    assert not s('studio.list')
    pauses=request('scan',b,min=500,db=-36)
    assert len(pauses)==3 and abs(pauses[0]['start']-1400)<20 and abs(pauses[0]['end']-2400)<20,pauses
    cut=request('create',b,**dict(blank,pauses=pauses))
    assert len(cut['items'])==3 and all(i['kind']=='audio' for i in cut['items'])
    emit(case='silence',detectedMs=pauses,invalidEditsRejected=len(errors),audioOnlyTakes=len(cut['items']))
    config=dict(cues=cues,order=[2,0],lead=120,tail=180,trimEnds=True,pauses=[])
    plan=request('plan',**config)
    assert plan==dict(removed=3400,duration=2600,ranges=[dict(start=4280,end=5580,at=0),dict(start=280,end=1580,at=1300)]),plan
    assert request('plan',**dict(config,pauses=[dict(start=0,end=6000)]))==plan
    guarded=request('plan',**dict(config,order=[0,1,2],pauses=[dict(start=0,end=6000)]))
    assert guarded['duration']==3900 and len(guarded['ranges'])==3
    monitor=request('audition',at=1300,**config)
    movie=s('file',dict(id=monitor['id']))
    actual=[sample(movie,t) for t in [.4,1.7]]
    assert all(c==name and abs(hz-target)<=6 for (c,hz),(name,target) in zip(actual,[('blue',800),('red',400)])),actual
    result=request('create',**config)
    assert result['revision']==2 and len(result['items'])==4
    assert [(i['text'],i['start'],i['length']) for i in result['items'] if i['kind']=='text']==[('秋天 海边',120,1000),('春天 海边',1420,1000)]
    assert [i['offset'] for i in result['items'] if i['kind']=='video']==[4280,280]
    s.kill()
    s.start()
    key=dict(id=result['id'])
    assert s('studio.open',key)==result
    versions=s('studio.history',key)
    assert [i['revision'] for i in versions]==[2,1],versions
    original=s('studio.transcript',dict(key,op='original'))
    assert original['items'][0]['length']==6000 and len(original['items'])==4
    back=s('studio.save',dict(film=dict(original,revision=2)))
    assert back['revision']==3 and s('studio.transcript',dict(key,op='original')) is None
    assert s('studio.save',dict(film=dict(result,revision=3)))['revision']==4
    assert sha(s.root/v['file'])==sha(path)
    emit(case='sentence-edit',original=6000,**plan,rendered=actual,history=[2,1],reopened=True,sourceUnchanged=True,undo=3,redo=4)

if __name__=='__main__':
    with Service() as s:check(s)
