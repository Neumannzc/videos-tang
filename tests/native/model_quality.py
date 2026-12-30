"""Run actual decoding, vector retrieval, speech and device checks on each variant."""
from patterns import *
from boards import BOARDS, normalize
import argparse

def verify(s, gpu):
    h=s('runtime.hardware')
    devices=['cpu']
    if gpu:
        assert h['gpus']
        devices.append('auto')
    items=['cpu']+(['cuda'] if gpu else [])+['clip-int8','clip-fp16','clip-fp32','sensevoice-int8','sensevoice-fp32']
    for key in items:
        if not any(x['id']==key and x['installed'] for x in s('runtime.models')['items']):
            s('runtime.model.import',dict(id=key,path=model_pack(key)))
    paths=[]
    for i,(name,_,_) in enumerate(BOARDS[:6]):
        path=s.folder/f'input{i}.mp4'
        ff('-loop','1','-i',Path('/usr/share/pixmaps/faces')/(name+'.jpg'),'-vf','scale=384:384','-t','0.8','-threads','2','-pix_fmt','yuv420p',path)
        paths.append(path)
    assets=load(s,paths+[ROOT/'.build/intelligence/zh.wav'])
    for device in devices:
        hw=s('runtime.model.storage',dict(action='settings',device=device))['hardware']
        selection=device
        for key in items:
            if key in ('cpu','cuda'):continue
            if device=='auto':
                if selection!='auto':
                    hw=s('runtime.model.storage',dict(action='settings',device='auto'))['hardware']
                else:
                    hw=s('runtime.hardware')
                selection='auto'
                item=next(i for i in s('runtime.models')['items'] if i['id']==key)
                if hw['selected']['free']<item['vram']*2**20:
                    fallback=s('runtime.model.benchmark',dict(id=key))
                    assert fallback['device']=='cpu' and fallback['fallback'],fallback
                    emit(model=key,device='low-vram',reason=fallback['fallback'])
                    other=max(hw['gpus'],key=lambda g:g['free'])
                    assert other['free']>=item['vram']*2**20,'No GPU has sufficient free memory'
                    selection=other['uuid']
                    hw=s('runtime.model.storage',dict(action='settings',device=selection))['hardware']
            expected='cpu' if device=='cpu' else hw['selected']['uuid']
            s('runtime.model.activate',dict(id=key))
            b=s('runtime.model.benchmark',dict(id=key))
            assert b['device']==expected and (b['launches']>0)==(device!='cpu'),b
            assert len(b['result']['samples'])==3 and min(b['result']['samples'])>0
            if key.startswith('clip'):
                ids=[v['id'] for v in assets[:6]]
                s('analyze_assets',dict(ids=ids,vision=True,force=True),True)
                top=[]
                for _,q,_ in BOARDS[:6]:
                    hits=s('semantic_search',dict(query=q,options=dict(ids=ids)))
                    top.append(ids.index(hits[0]['asset']))
                quality=dict(top=top,correct=sum(i==p for i,p in enumerate(top)))
                assert quality['correct']>=5,(key,quality)
            else:
                asset=assets[-1]['id']
                s('analyze_assets',dict(ids=[asset],voice=True,force=True),True)
                words=normalize(''.join(c['text'] for c in s('studio.insight',dict(id=asset))['subtitles']))
                assert '开放时间' in words and '下午' in words,words
                quality=dict(recognized=words)
            last=next(x['last'] for x in s('runtime.models')['items'] if x['id']==key)
            assert last['device']==expected and (last['launches']>0)==(device!='cpu'),last
            emit(model=key,device=device if selection==device else 'GPU '+str(hw['selected']['index']),kernels=last['launches'],samples=b['result'],peakRam=b['peakRam'],peakVram=b['peakVram'],**quality)
    if gpu and len(h['gpus'])>1:
        secondary=h['gpus'][1]['uuid']
        s('runtime.model.storage',dict(action='settings',device=secondary))
        for key in ('clip-fp32','sensevoice-int8'):
            b=s('runtime.model.benchmark',dict(id=key))
            assert b['device']==secondary and b['launches']>0,b
            emit(model=key,device='GPU 1',kernels=b['launches'])

    if gpu and s.tmp:
        # Simulate disconnecting a manually selected device on restart.
        # Only modify an ephemeral test profile, never a supplied --home.
        settings=Path(s('runtime.models')['storage']['location']).parent/'settings.json'
        config=json.loads(settings.read_text())
        config['device']='GPU-disconnected'
        settings.write_text(json.dumps(config))
        s.kill()
        s.start()
        for key in ('clip-int8','sensevoice-int8'):
            b=s('runtime.model.benchmark',dict(id=key))
            assert b['device']=='cpu' and b['launches']==0 and b['fallback'],b
            emit(model=key,device='fallback',reason=b['fallback'])

if __name__=='__main__':
    args=argparse.ArgumentParser()
    args.add_argument('--gpu',action='store_true')
    args.add_argument('--home',type=Path)
    a=args.parse_args()
    with Service(a.home,init=not a.home or not (a.home/'workspace/.tang-workspace').exists()) as s:
        verify(s,a.gpu)
