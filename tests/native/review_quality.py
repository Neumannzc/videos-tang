"""Intentional black, freeze, silence and real Pango text collisions."""
from copy import deepcopy
from pathlib import Path
import json
from review import Service, inputs, make, refresh, item, uid, emit, sha


def arrange(s):
    ids=inputs(s,['现场记录','备选镜头'])
    p=make(s,ids)
    f=s('studio.open',dict(id=p['film']))
    one=f['items'][0]
    f['items'].append(dict(deepcopy(one),start=2200,length=1400,id=uid(),freeze=True,silent=True))
    f['tracks'].append(dict(f['tracks'][2],id=uid()))
    for n,x in enumerate((0,0,60)):
        item(f,track=-1 if n==1 else 2,text='字幕第 '+str(n+1)+' 句',textRole='subtitle',start=100 if n<2 else 550,length=380,x=x)
    return refresh(s,p,f)


def run():
    with Service() as s:
        p=arrange(s)
        quality=p['preview']['quality']
        assert quality['measured'] and quality['audio'] and not quality['truncated'],quality
        bycode={i['code']:i for i in quality['issues']}
        assert {'black','freeze','silence','captionOverlap','captionOutside'}<=bycode.keys(),quality
        assert abs(bycode['black']['start']-1000)<35 and abs(bycode['black']['end']-2200)<35,quality
        assert abs(bycode['silence']['start']-1000)<80 and bycode['silence']['end']>=3500,quality
        emit(case='measure',revision=p['revision'],findings={k:[v['start'],v['end']] for k,v in bycode.items()})
        key=bycode['black']['id']
        a=dict(id=p['id'],revision=p['revision'])
        edit=dict(**a,issue=key,action='expect')
        s('edit_video',dict(edit,issue=uid()),fail=True)
        q=s('edit_video',edit,True)
        assert q['expectedIssues']==[key] and q['preview']==p['preview']
        q=s('edit_video',dict(edit,action='unexpect'),True)
        assert not q['expectedIssues']
        s('edit_video',edit)
        f=s('studio.open',dict(id=p['film']))
        f['name']='版面再检查'
        p=refresh(s,p,f)
        assert p['preview']['stats']['hits']>0 and not p.get('expectedIssues')
        assert p['preview']['quality']['issues']==quality['issues']
        assert '版本' in s('edit_video',edit,fail=True)
        a.update(revision=p['revision'])
        s('edit_video',dict(edit,revision=p['revision']))
        done=s('control_video',dict(**a,action='approve'),True)
        manifest=json.loads(Path(done['manifestPath']).read_text())
        assert done['state']=='done' and manifest['sha256']==sha(done['outputPath'])
        assert manifest['expectedIssues']==[key] and manifest['quality']['measured']
        assert manifest['reviewQuality']==p['preview']['quality']
        assert {i['code'] for i in manifest['quality']['issues']}==bycode.keys()
        emit(case='deliver',confirmed=1,undo=True,revisionGuard=True,cached=True,verified=True)
        muted=make(s,[p['spec']['ids'][0]],silent=True)
        assert muted['preview']['quality']['measured']
        assert not any(i['code']=='noAudio' for i in muted['preview']['quality']['issues'])
        emit(case='muted',noAudioWarning=False)


if __name__=='__main__':run()
