"""Opt-in final video cache. Exercise the real daemon, muxer and review gate."""
from patterns import *
from studio import out,save
from review import inputs,make,refresh
from timeline import check_codes


def digest(path,track='v'):
    return ff('-i',path,'-map','0:'+track+':0','-c','copy','-f','hash','-hash','sha256','-').decode().strip()


def subtitles(f):
    for i in range(3):
        item(f,track=2,start=i*4000+320,length=2140,text='字幕 '+str(i+1),textRole='subtitle',y=36)


def render(s,f,case,segments,hits=0,video=False,start=0,end=12000,**opts):
    j=out(s,f,start,end,reuse=True,**opts)
    st=j['stats']
    assert st.get('verifiedReuse') and not st.get('reuseFallback'),st
    assert st['segments']==segments and st['hits']==hits and st['videoHit']==video,st
    assert not st['audioHits'] and (st['cacheWritten']>0)!=video,st
    emit(case=case,**st)
    return j['path']


def common(s,source):
    f=film('复用与损坏回退')
    item(f,source,length=12000)
    subtitles(f)
    f=s('studio.create',dict(film=f))
    root=s.root/'.tang-workspace/cache/segments'
    preview=s('studio.monitor',dict(film=f,at=0,length=10000,resolution=480))
    assert preview['stats'].get('verifiedReuse') is None and not list(root.glob('final-*'))
    original=out(s,f,0,12000)
    assert not original['stats'].get('reuse') and not list(root.glob('final-*'))
    first=render(s,f,'first',3)
    whole=render(s,f,'same',3,3,True)
    assert digest(first)==digest(whole) and digest(first,'a')==digest(whole,'a')
    assert len(list(root.glob('final-*')))==4
    f['items'][2]['text']='第二句更新'
    save(s,f)
    changed=render(s,f,'one-caption',3,2)
    assert digest(changed)!=digest(first) and digest(changed,'a')==digest(first,'a')
    f['items'][0]['gain']=70
    save(s,f)
    adjusted=render(s,f,'gain',3,3,True)
    assert digest(changed)==digest(adjusted) and digest(adjusted,'a')!=digest(changed,'a')
    for path in (first,whole,changed,adjusted):
        assert codes(path)==list(range(300))
        ticks=pulses(path)
        assert len(ticks)==12 and max(abs(a-n*1000) for n,a in enumerate(ticks))<=40,ticks
    # Replace bytes without changing the file length. The next export must
    # not consume any corrupt bytes, even when the expected revision matches.
    for candidate in root.glob('final-*.mp4'):
        if digest(candidate)==digest(adjusted):
            with candidate.open('r+b') as fp:
                old=fp.read(1);fp.seek(0);fp.write(bytes([old[0]^1]))
            break
    else:raise AssertionError('no full stream')
    repaired=out(s,f,0,12000,reuse=True)
    assert repaired['stats'].get('reuseFallback') and codes(repaired['path'])==list(range(300)),repaired['stats']
    emit(case='corrupt-rejected',fallback=True,correctFrames=300)
    render(s,f,'rebuild',3,3)
    f['items'][2]['style']['font']='serif'
    save(s,f)
    render(s,f,'font',3,2)
    f['items'][2].update(start=3820,length=1500)
    save(s,f)
    render(s,f,'straddle',3,1)
    f['items'][0]['offset']=160
    save(s,f)
    shifted=render(s,f,'source-range',3,0)
    assert codes(shifted)==list(range(4,304))
    render(s,f,'bitrate',3,0,bitrate=3)
    render(s,f,'fractional-range',3,0,fps=29.97,start=300,end=11590)
    f['tracks'][0]['muted']=True
    save(s,f)
    silent=render(s,f,'mute',3,3,True)
    assert len(frames(silent))==1
    s('cache.clear')
    assert not list(root.glob('final-*'))
    render(s,f,'cleared',3)
    s('cache.clear')


def picture(s,source,vfr):
    f=film('直出')
    item(f,source,length=12000)
    f=s('studio.create',dict(film=f))
    hevc=render(s,f,'hevc-direct',1,codec='hevc')
    same=render(s,f,'hevc-reuse',1,1,True,codec='hevc')
    assert digest(hevc)==digest(same) and codes(same)==list(range(300))
    audio=out(s,f,0,12000,codec='wav',reuse=True)
    assert audio['stats']['engine']=='audio' and not audio['stats'].get('reuse')
    f=film('变帧率')
    item(f,vfr,length=12000)
    f=s('studio.create',dict(film=f))
    a=render(s,f,'vfr',3)
    b=render(s,f,'vfr-repeated',3,3,True)
    assert digest(a)==digest(b)
    emit(case='vfr-timing',**check_codes('vfr',b,stamps('vfr'),0,12000))
    f=film('速度曲线与倒放')
    item(f,source,length=12000,offset=4500,speed=.5,endSpeed=1.5,reverse=True)
    f=s('studio.create',dict(film=f))
    a=render(s,f,'ramp',3,codec='hevc')
    want=[math.floor((4500+12000-t*.5-t*t/24000-.001)/40+1e-7) for t in range(0,12000,40)]
    assert codes(a)==want
    f=film('邻段与跨段转场')
    item(f,source,length=4000,offset=1000)
    item(f,source,start=4000,length=8000,offset=5500,intro='dissolve',introMs=480)
    subtitles(f)
    f=s('studio.create',dict(film=f))
    render(s,f,'transition',3)
    f['items'][0]['offset']=3000
    save(s,f)
    updated=render(s,f,'previous-changed',3,1)
    check=out(s,f,0,12000)
    assert codes(updated)==codes(check['path'])
    f['items'][0].update(asset=vfr['id'],sha=vfr['sha'])
    save(s,f)
    render(s,f,'replace-neighbour',3,1)
    f['items'][1]['grade']['light']=9
    save(s,f)
    render(s,f,'grade',3,1)
    f['tracks'][2]['hidden']=True
    save(s,f)
    render(s,f,'hide-row',3,0)


def mixed_audio(s,source):
    # Ducking is driven by other audible tracks. Edit a subtitle and move the
    # accompanying voice in the same revision, then change only its level.
    bed,=load(s,[fixture(s.folder,24,duration=9)])
    f=film('旁白与自动压低')
    item(f,source,length=8000,silent=True)
    item(f,track=2,start=4400,length=1800,text='第二段',textRole='subtitle',y=36)
    item(f,bed,track=3,kind='audio',start=4400,length=1800)
    item(f,bed,track=4,kind='audio',length=8000,duck=True)
    f=s('studio.create',dict(film=f))
    first=render(s,f,'duck',2,end=8000)
    f['items'][1].update(text='现在开始',start=5100)
    f['items'][2]['start']=5100
    save(s,f)
    new=render(s,f,'move-caption-and-voice',2,1,end=8000)
    assert digest(new)!=digest(first) and digest(new,'a')!=digest(first,'a')
    assert digest(new,'a')==digest(out(s,f,0,8000)['path'],'a')
    f['items'][2]['gain']=0
    save(s,f)
    muted=render(s,f,'duck-level',2,2,True,end=8000)
    assert digest(muted)==digest(new) and digest(muted,'a')!=digest(new,'a')
    assert digest(muted,'a')==digest(out(s,f,0,8000)['path'],'a')
    emit(case='duck-remix',identicalToFull=True,shiftedVoice=True,changedLevel=True)


def effects(s,source):
    f=film('原片与调色',640,360)
    item(f,source,length=2000)
    item(f,track=2,start=180,length=1500,text='明度',textRole='subtitle',y=36)
    f=s('studio.create',dict(film=f))
    cap=s('studio.gpu',dict(force=True))
    plain=out(s,f,0,2000,device='auto',reuse=True)
    assert plain['stats']['gpuLayers']==0
    # The timecode is black and white, so a positive gain clips at white.
    f['items'][0]['grade']['light']=-20
    save(s,f)
    graded=out(s,f,0,2000,device='auto',reuse=True)
    stats=graded['stats']
    assert not stats['hits'],stats
    assert digest(graded['path'])!=digest(plain['path']),stats
    assert not cap.get('effects') or stats['gpuLayers']>0,stats
    assert codes(plain['path'])==codes(graded['path'])==list(range(50))
    render(s,f,'grade-reuse',1,1,True,end=2000,device='auto')
    emit(case='effects',supported=bool(cap.get('effects')),encoder=stats['encoder'],neutral=0,graded=stats['gpuLayers'])


def middle(s,source):
    # Two adjacent misses starting at an index other than zero. A fractional
    # output rate keeps segment boundaries off the whole-second time grid.
    f=film('跨段重算')
    item(f,source,length=16000)
    item(f,track=2,start=7900,length=1200,text='初稿',textRole='subtitle',y=36)
    f=s('studio.create',dict(film=f))
    opts=dict(start=300,end=15600,device='auto',codec='hevc',fps=29.97)
    first=render(s,f,'middle-first',4,**opts)
    f['items'][1]['text']='修改跨越两个片段的字幕'
    save(s,f)
    updated=out(s,f,reuse=True,**opts)
    st=updated['stats']
    assert st.get('verifiedReuse') and not st.get('reuseFallback') and st['hits']==2,st
    assert st['encoderStarts']==(1 if 'nvenc' in st['encoder'] else 2),st
    full=out(s,f,**opts)
    assert codes(first)==codes(updated['path'])==codes(full['path'])
    assert digest(first)!=digest(updated['path']) and digest(full['path'],'a')==digest(updated['path'],'a')
    emit(case='middle-two',audioEqual=True,matchingTimecodes=True,**st)


def delivery(s):
    ids=inputs(s,['原片一','原片二'])
    p=make(s,ids,count=2,firstAsset=ids[0],mustUseAll=True)
    f=s('studio.open',dict(id=p['film']))
    item(f,start=0,length=700,track=2,text='当前版本',textRole='title',y=32)
    revised=refresh(s,p,f)
    assert revised['state']=='review' and p['revision']!=revised['revision']
    f=s('studio.open',dict(id=p['film']))
    scale=540/min(f['width'],f['height'])
    wh={k:round(f[k]*scale/2)*2 for k in ['width','height']}
    render(s,f,'deliver-prime',1,end=2000,**wh)
    args=dict(id=p['id'],action='approve',revision=p['revision'],reuse=True)
    msg=s('control_video',args,True,fail=True)
    assert '审片' in msg or '版本' in msg
    done=s('control_video',dict(args,revision=revised['revision']),True)
    v=done['output']
    assert v['stats'].get('videoHit') and v['verified'] and v['revision']==f['revision'],v['stats']
    source=json.loads(Path(done['manifestPath']).read_text())
    assert source['sha256']==sha(done['outputPath'])
    assert source['verification']['firstByAsset'][ids[0]]==0 and len(v['stats']['firstVisibleFrames'])==2
    emit(case='approved-delivery',currentRevision=f['revision'],oldRejected=True,verified=True,whole=True,manifest=True,visible=2)


if __name__=='__main__':
    with Service() as s:
        a,vfr=load(s,[folder()/'long.mp4',folder()/'vfr.mp4'])
        common(s,a)
        picture(s,a,vfr)
        mixed_audio(s,a)
        effects(s,a)
        middle(s,a)
        delivery(s)
