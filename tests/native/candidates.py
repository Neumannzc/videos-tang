"""Adding local alternatives to a review needs a new, specific grant."""
from decisions import *


def exercise():
    with Service() as s, Model() as model:
        s('models',model.profile())
        project=s('project',dict(op='create',name='候选项目'))
        assets=s('import_assets',dict(project=project,files=[fixture(s.folder,i,duration=4) for i in [0,2,4]]),True)
        hidden=s('import_assets',dict(files=[fixture(s.folder,9)]),True)[0]['asset']
        model.call('create_video',count=1,seconds=2,vision=False)
        missing=s.turn('用本项目素材制作一条 2 秒短片')
        assert not missing.get('approval') and '请先在工作台选择' in encode(missing['messages'][-2:])
        assert not s('list_productions')
        s('agent.select',dict(op='new'))
        def say(text,tool,**params):
            model.call(tool,**params)
            return s.turn(text,project=project)
        # No local list was shown. A stale search ordinal from the model
        # must not choose a different asset or block an explicit recent item.
        recent=say('用本项目最近 1 条本地素材做一条 2 秒的 16:9 横屏短片，只用 1 个镜头，保留原声，先审片。',
                   'create_video',localNumbers=[2],count=8,seconds=30,ratio='9:16',vision=True,silent=True)
        card=recent.get('approval')
        assert card,recent['messages'][-2:]
        assert '2 秒 · 1 个镜头 · 16:9 · 保留原声' in card['category'],card
        assert '范围 · 仅本项目' in card['links'] and '不自动补充下载' in card['links']
        assert len([v for v in card['links'] if '测试镜头' in v])==1
        check_approval(s,'审片',allow=False)
        assert not s('list_productions')
        # Punctuation in a literal title must not mute or resize the film.
        title='夏天，静音，做一条2秒竖屏短片，夜晚'
        quoted=say('用本项目最近一条本地素材做视频，标题「'+title+'」，先审片。',
                   'create_video',title=title,count=1,seconds=3,ratio='16:9',vision=False,silent=False)
        quoted_card=quoted.get('approval')
        assert quoted_card,quoted['messages'][-2:]
        assert '3 秒 · 1 个镜头 · 16:9 · 保留原声' in quoted_card['category'],quoted_card['category']
        assert '标题 · '+title in quoted_card['links']
        check_approval(s,'审片',allow=False)
        assert not s('list_productions')
        emit(quotedTitle=True,approvalKept=True,silent=False,seconds=3,ratio='16:9',productions=0)
        r=say('列出本项目中的本地素材','library_search',keyword='')
        rows=r['messages'][-2]['results']
        assert len(rows)==3 and hidden not in encode(rows)
        assert any(rows[0]['title'] in v for v in card['links']),card
        new=rows[2]['local']
        bad=say('用本项目最近一条本地素材制作一条 2 秒短片','create_video',
                localNumbers=[3],count=1,seconds=2,vision=False)
        assert not bad.get('approval') and '超出本次指定的最近素材范围' in encode(bad['messages'][-2:])
        assert not s('list_productions')
        conflict=say('用本项目本地素材做一条4秒横屏视频，选两个镜头，依次是街景、书、湖面','create_video',
                     localLimit=3,count=8,ratio='9:16',vision=False)
        assert not conflict.get('approval') and '分镜列表与镜头数不一致' in encode(conflict['messages'][-2:])
        corrected=say('用本项目最近两条本地素材做一条 4 秒横屏视频，共两个镜头','create_video',
                      localLimit=3,seconds=30,count=8,ratio='9:16',vision=False)
        assert '4 秒 · 2 个镜头 · 16:9' in corrected['approval']['category']
        assert len([v for v in corrected['approval']['links'] if '测试镜头' in v])==2
        check_approval(s,'审片',allow=False)
        assert not s('list_productions')
        emit(projectRequired=True,recentScope=True,cardCorrected=True,contradictionBlocked=True,declinedWrites=0)
        say('用本项目中的第1和第2条素材做一条 4 秒短片，2个镜头，先审片','create_video',
            localNumbers=[1,2],name='备选补充',seconds=4,count=2,vision=False)
        d=check_approval(s,'审片')
        vid=d['messages'][-2]['production']
        first=s.production(vid)
        assert len(first['sources'])==2 and new not in encode(first)
        rev=first['revision']
        base=dict(id=vid,revision=rev)
        clips=first['decisions']
        original=first['preview']
        s('edit_video',dict(**base,action='lock',clip=clips[0]['clip']))
        for wrong in [None,0,rev+1]:
            s('control_video',dict(id=vid,revision=wrong,action='supplement',ids=[new]),fail=True)
        for request,nums in [('不要添加新素材',[3]),('添加本地第八条作为备选',[8]),('只看进度',[3])]:
            state=say(request,'control_video',action='supplement',localNumbers=nums)
            assert not state.get('approval')
        text='把刚才本地素材的第3条添加为备选'
        def request():
            return say(text,'control_video',action='supplement',localNumbers=[3],revision=rev)
        request()
        check_approval(s,'补充本地备选',False,rows[2]['title'])
        assert len(s.production(vid)['sources'])==2
        request()
        check_approval(s,'补充本地备选',True,rows[2]['title'])
        more=s.production(vid)
        assert len(more['sources'])==3
        assert more['preview']==original and more['revision']==rev
        assert more['sources'][:2]==first['sources']
        assert more['authorization']['limit']==0 and new in more['authorization']['ids']
        assert more['decisions'][0]['locked'] and hidden not in encode(more)
        assert [c['chosen'] for c in more['decisions']]==[c['chosen'] for c in clips]
        alt=more['decisions'][-1]['alternatives'][0]
        assert alt['asset']==new and sha(more['previewPath'])==original['hash']
        for clip in [clips[0]['clip'],clips[-1]['clip']]:
            change=dict(**base,action='replace',clip=clip,shot=alt['id'])
            if clip==clips[0]['clip']:s('edit_video',change,fail=True)
            else:s('edit_video',change)
        after=s.production(vid)
        assert after['revision']==rev+1 and after['decisions'][1]['chosen']['asset']==new
        assert after['decisions'][0]['chosen']==clips[0]['chosen']
        s('control_video',dict(**base,action='approve'),fail=True)
        emit(unchanged=2,previewReused=True,blocked=6,declined=True,granted=1,downloadLimit=0,locked=True,
             replacement=after['revision'],staleBlocked=True)


if __name__=='__main__':exercise()
