"""End-to-end acceptance story. Scene names on synthetic charts test selection
by metadata; caption inference, audio, frame rendering and files are real."""
from decisions import *
import shutil

def spoken(folder,index,title):
    src=fixture(folder,index,width=540,height=960,duration=10.48,audio=False)
    dest=folder/f'{title}.mp4'
    ff('-i',src,'-i',ROOT/'.build/intelligence/zh.wav','-map','0:v','-map','1:a','-af','apad','-shortest','-t','10.48',
       '-c:v','copy','-c:a','aac','-ar','48000',dest)
    return dest
def story():
    with site() as (s,p), Model(True) as m:
        enable_models(s,'sensevoice-int8')
        folder=p.folder
        s('models',m.profile())
        project=s('project',dict(op='create',name='行程'))
        outside=s('import_assets',dict(files=[fixture(folder,10)]),True)[0]['asset']
        local=s('import_assets',dict(project=project,files=[spoken(folder,1,'海边'),spoken(folder,2,'街景')]),True)
        sea,street=(r['asset'] for r in local)
        k1=p.add(3,'咖啡店','咖啡店',clip=spoken(folder,3,'咖啡店'))
        k2=p.add(4,'日落','日落',part=2,clip=spoken(folder,4,'日落'))
        m.call('library_search',keyword='街景')
        found=s.turn('查找本项目里的街景素材',project=project)['messages'][-2]['results']
        assert [v['local'] for v in found]==[street]
        # A small local model supplied the scope as a title for this browse request.
        m.call('library_search',keyword='本项目')
        msgs=s.turn('请列出本项目素材',project=project)['messages']
        rows=msgs[-2]['results']
        assert {v['local'] for v in rows}=={street,sea}
        head=next(n for n,v in enumerate(rows,1) if v['local']==street)
        s('agent.send',dict(text='查询所有本地素材'),fail=True)
        s('agent.send',dict(text='查询本项目素材',project='1'*32),fail=True)
        def produce():
            m.call('create_video',name='行程剪影',localNumbers=[1,2],firstLocalNumber=head,vision=False,
                  count=3,ratio='9:16',seconds=30,queries=['街景','咖啡店','日落'],silent=False,captions=True,maxDownloads=2)
        produce()
        ask=f'用本项目素材做一条 30 秒竖屏短片，先街景，再咖啡店，最后日落。开头用我指定的原片（第{head}条）。缺素材时最多从 B 站补两条，保留原声，加字幕，先审片。'
        card=s.turn(ask,project=project)
        assert '开头必用 · 街景' in encode(card['approval']) and '最多 2 条' in encode(card['approval']),card
        assert not p.trace() and not p.trace('query')
        t=time.monotonic()
        d=check_approval(s,'审片')
        vid=d['messages'][-2]['production']
        first=s.production(vid,timeout=300)
        old=s('open_film',dict(id=first['film']))
        title=lambda prod:[d['chosen']['title'] for d in prod['decisions']]
        assert first['duration']==30000 and title(first)==['街景','咖啡店','日落'],title(first)
        assert first['authorization']['firstAsset']==street and outside not in encode(first)
        assert p.trace()==[k1,k2] and p.trace('query')==['咖啡店','日落'],p.trace()
        assert all(a.get('sha') for a in first['sources'])
        assert all(i.get('silent')==False for i in old['items'] if i['kind']=='video')
        assert first['preview']['media']['audio'] and any(i['kind']=='text' for i in old['items'])
        emit(step='review',time=round(time.monotonic()-t,3),shots=title(first),downloads=p.trace(),queries=p.trace('query'),
           duration=first['duration'],sources=len(first['sources']),revision=first['revision'],captions=sum(i['kind']=='text' for i in old['items']))
        m.call('edit_video',action='lock',number=1)
        m.call('edit_video',action='replace',number=3,query='海边')
        state=s.turn('锁住开头，把最后的日落换成海边',project=project)
        assert state['approval']
        check_approval(s,'锁定')
        state=check_approval(s,'替换',hint='海边')
        assert state['messages'][-2]['role']=='tool',state['messages'][-3:]
        second=s.production(vid)
        assert title(second)==['街景','咖啡店','海边'] and second['revision']==first['revision']+1
        assert second['decisions'][0]['locked'] and second['captionReview']
        assert second['decisions'][0]['chosen']==first['decisions'][0]['chosen']
        assert second['decisions'][2]['chosen']['asset']==sea
        assert p.trace()==[k1,k2]
        emit(step='revised',shots=title(second),version=second['revision'],locked=True,captionReview=len(second['captionReview']))
        s('control_video',dict(action='approve',id=vid,revision=first['revision']),fail=True)
        s('edit_video',dict(action='replace',id=vid,clip=second['decisions'][0]['clip'],shot=first['decisions'][2]['chosen']['id'],revision=second['revision']),fail=True)
        m.call('control_video',action='approve')
        card=s.turn('导出这个版本',project=project)
        assert card.get('approval')
        f=s('open_film',dict(id=second['film']))
        f['name']='行程剪影 · 复核'
        s('studio.save',{'film':f})
        rejected=check_approval(s,'导出成片')
        assert rejected['messages'][-2]['role']=='error' and not s.production(vid).get('output'),rejected['messages'][-2:]
        fresh=s('control_video',dict(action='refresh',id=vid,revision=second['revision']+1),True)
        assert fresh['state']=='review'
        m.call('control_video',action='approve',revision=fresh['revision'])
        d=s.turn('确认导出成片',approve=True,project=project)
        assert d['messages'][-2]['role']=='tool'
        done=s.production(vid,'done',timeout=240)
        assert done['approved']==fresh['revision']
        v,a=frames(done['outputPath'])
        assert int(v['nb_read_frames'])==900 and int(v['width'])==1080 and int(v['height'])==1920
        assert abs(float(v['duration'])-float(a['duration']))<=1/30
        sheet=json.loads(Path(done['manifestPath']).read_text())
        assert len(sheet['clips'])==3 and sheet['sha256']==sha(done['outputPath'])
        assert [i['source']['asset'] for i in sheet['clips']]==[i['chosen']['asset'] for i in fresh['decisions']]
        assert set(done['spec']['requiredIds'])=={street} and sheet['clips'][0]['source']['asset']==street
        assert len(s('list_productions'))==1 and len(s('list_films'))==1
        assert len(s('library_search',dict(project=project)))==4
        assert len(p.trace())==2
        emit(step='delivered',staleApprovalBlocked=True,fingerprint=True,revision=fresh['revision'],encoder=sheet['encoder'],
             frames=v['nb_read_frames'],width=v['width'],height=v['height'],audio=a['duration'],video=v['duration'],sources=len(sheet['clips']))
if __name__=='__main__':story()
