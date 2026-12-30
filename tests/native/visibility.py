"""A reference on the timeline isn't a visible clip. Inspect final render receipts."""
from patterns import *
from copy import deepcopy


def run():
    with Service() as s:
        a,b,c=load(s,[fixture(s.folder,i,640,360,duration=2.4) for i in (1,3,5)])
        spec=dict(ids=[a['id'],b['id']],firstAsset=a['id'],mustUseAll=True,
                  resolution=540,device='cpu',vision=False,count=2,seconds=2,ratio='16:9')
        v=s('create_video',dict(**spec,delivery='export'),True)
        assert v['state']=='done',v.get('error')
        original=json.loads(Path(v['manifestPath']).read_text())
        assert [c['firstVisibleFrame'] for c in original['clips']]==[0,30]
        assert original['verification']['visibleAssets']==spec['ids']
        emit(directFrames=[0,30],engine=v['output']['engine'])
        p=s('create_video',spec,True)
        key=p['id']
        assert p['state']=='review'
        f=s('studio.open',dict(id=p['film']))
        one,two=f['items']
        assert one['asset']==a['id'] and two['asset']==b['id']
        def track(hidden=False):
            t=next(t for t in f['tracks'] if t['kind']=='video')
            new=dict(t,id=uid(),muted=True,hidden=hidden)
            f['tracks'].append(new)
            return new['id']
        upper=dict(deepcopy(two),track=track(),start=0,id=uid(),fit='stretch',silent=True)
        f['items'].append(upper)
        hidden=dict(deepcopy(two),track=track(True),start=0,id=uid(),asset=c['id'],sha=c['sha'],silent=True)
        f['items'].append(hidden)
        def change():
            saved=s('studio.save',dict(film=f,checkpoint=True))
            f['revision']=saved['revision']
            return dict(id=key,revision=saved['revision'])
        one['opacity']=0
        assert '可见' in s('control_video',dict(**change(),action='refresh'),fail=True)
        one['opacity']=100
        path=s.root/'exports'
        for test in ('covered','offscreen','masked','partial'):
            upper['opacity']=100 if test=='covered' else 50
            one['x']=200 if test=='offscreen' else 0
            one['mask'].update(type='rect' if test=='masked' else 'none',invert=True,w=160,h=160)
            args=change()
            r=s('control_video',dict(**args,action='refresh'),True)
            assert r['state']=='review',r.get('error')
            s('control_video',dict(**args,action='approve'))
            result=s.production(key,'done' if test=='partial' else 'failed')
            if test!='partial':
                assert '不可见' in result['error'],result['error']
                assert len(list(path.glob('*.mp4')))==len(list(path.glob('*.sources.json')))==1
                emit(case=test,refused=True,noPartial=True)
        manifest=json.loads(Path(result['manifestPath']).read_text())
        frames_by_id={r['clip']:r['firstVisibleFrame'] for r in manifest['clips']}
        assert frames_by_id=={one['id']:0,two['id']:30,hidden['id']:None,upper['id']:0},frames_by_id
        assert manifest['verification']['visibleAssets']==spec['ids']
        assert manifest['verification']['requiredIds']==spec['ids']
        assert sha(result['outputPath'])==manifest['sha256']
        assert not list(path.glob('.tang-stage-*'))
        emit(case='partial',transparentRefused=True,hiddenNotCounted=True,mandatory=2,contributingClips=3,frames=[0,30,0])


if __name__=='__main__':run()
