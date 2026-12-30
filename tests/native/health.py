"""Provider corruption and cross-workspace transcript isolation."""
from patterns import *
import sqlite3

def run():
    with Model() as m, Service() as s:
        folder=s.folder
        info=s('models',m.profile())
        active=info['active']
        s.turn('模拟本地消息')
        sid=s('agent.state')['current']
        db=s.root/'.tang-workspace/index.sqlite'
        config=folder/'data/tang-video/native/providers.json'
        raw=config.read_bytes()
        config.write_bytes(b'{"profiles": [')
        view=s('snapshot')
        assert view['models'].get('problem') and not view['models']['available'] and view['lib']['id']==s.info['workspace']
        assert not any(p.get('hasKey') for p in view['models']['profiles'])
        s('agent.send',dict(text='不要改发别的渠道'),fail=True)
        assert len(m.records)==1
        s('models',m.profile(),fail=True)
        assert config.read_bytes()==b'{"profiles": ['
        after=s('models',dict(action='repair'))
        assert Path(after['backup']).read_bytes()==b'{"profiles": [' and after['active']!=active
        s('models',dict(action='repair'),fail=True)
        assert m.key.encode() not in raw and m.key.encode() not in config.read_bytes()
        config.unlink()
        private=s.folder/'arbitrary'
        private.write_bytes(b'inaccessible')
        config.symlink_to(private)
        s('models',dict(action='repair'),fail=True)
        assert private.read_bytes()==b'inaccessible' and config.is_symlink()
        config.unlink()
        config.write_bytes(raw)
        assert s('snapshot')['models']['active']==active
        s('shutdown');s.process.wait(timeout=10);s.kill()
        bad={}
        con=sqlite3.connect(db)
        with con:
            for i,broken in enumerate([None,{},dict(title='坏会话',messages=['text']),dict(messages=[dict(role='tool',text='损坏',jobs='not an array')]),
                    dict(messages=[dict(role='tool',text='损坏',hits=[dict(asset=uid(),start=10,end=1)])]),dict(messages=[dict(role='other',text='无效')]),
                    dict(messages=[dict(role='tool',text='错误结果',results=[dict(title='只有标题')])]),dict(messages=[])]):
                key=uid()
                meta=dict(info=dict(id=key,workspace=s.info['workspace'] if i<7 else uid(),title='坏会话',updated=i))
                bad[key]='malformed' if broken is None else encode({**meta,**broken})
                con.execute('INSERT INTO conversations VALUES(?,?,?,?)',(key,i,'坏会话',bad[key]))
            con.execute("UPDATE native_state SET data=? WHERE key='chat'",(key,))
        con.close()
        s.start()
        chat=s('agent.state')
        assert len(chat['history'])==1 and chat['damaged']==len(bad) and not chat.get('current')
        assert not next(p['hasKey'] for p in s('snapshot')['models']['profiles'] if p['id']==active)
        for key in bad:s('agent.select',dict(op='open',id=key),fail=True)
        s('agent.select',dict(op='open',id=sid))
        con=sqlite3.connect(db)
        with con:
            assert all(con.execute('SELECT data FROM conversations WHERE id=?',(key,)).fetchone()[0]==text for key,text in bad.items())
            con.execute('UPDATE conversations SET data=? WHERE id=?',('malformed',sid))
        con.close()
        s('agent.select',dict(op='new'))
        s('agent.select',dict(op='open',id=sid),fail=True)
        assert not s('agent.state').get('current')
        emit(malformed=len(bad),historyProtected=True,offlineAvailable=True,explicitRepair=True,staleBlocked=True)
def revocation():
    with Model() as m,Service() as a:
        cfg=a('models',m.profile())
        active=cfg['active']
        assert cfg['profiles'][-1]['temporary']
        # Both engines serve the same desktop user but distinct workspaces.
        with Service(a.folder,name='another') as b:
            assert not b('snapshot')['models']['profiles'][-1]['hasKey']
            b('models',dict(id=active,action='reset'))
            assert not a('snapshot')['models']['profiles'][-1]['hasKey']
            a('agent.send',dict(text='不得使用已停用密钥'),fail=True)
            assert not m.records
            cfg=b('models',dict(m.profile(),id=active))
            assert cfg['profiles'][-1]['temporary']
            b.turn("临时验证")
            assert len(m.records)==1
            a('models',dict(id=active,action='delete'))
            b('agent.send',dict(text='已删除'),fail=True)
        for path in (a.folder/'data').rglob('*'):
            if path.is_file() and path.stat().st_size<1024*1024:
                assert m.key.encode() not in path.read_bytes()
        emit(crossWorkspaceRevocation=True,temporaryNeverShared=True)
def discovery():
    for anth in (True,False):
        with Model(anth) as m, Model() as other, Service() as s:
            initial=s('snapshot')['models']
            draft=m.profile()
            assert s('models.discover',{**draft,'models':[],'selected':''})['models']==['demo-a','demo-b']
            s('pi.test',dict(draft,draft=True))
            assert s('snapshot')['models']==initial
            assert not (s.folder/'data/tang-video/native/providers.json').exists()
            active=s('models',draft)['active']
            saved=dict(draft,id=active,key='')
            assert s('models.discover',saved)['models']==['demo-a','demo-b']
            for op in ('pi.test','models.discover'):
                s(op,dict(saved,draft=True,baseUrl=other.profile()['baseUrl']),fail=True)
            assert other.list_requests==0 and not other.records
            for status,reason in [(401,'密钥'),(404,'不支持'),(302,'重定向'),(429,'限流')]:
                m.list_status=status
                before=m.list_requests
                msg=s('models.discover',saved,fail=True)
                assert m.list_requests==before+1 and reason in msg and m.key not in msg,msg
            m.list_status=200
            m.catalog=[]
            assert '未返回' in s('models.discover',saved,fail=True)
            m.catalog=[m.key,'demo-a']
            assert s('models.discover',saved)['models']==['demo-a']
            assert s('snapshot')['models']['active']==active
    emit(draft=True,discovery=True,protocols=2,redirects=False)

def model_parameters():
    with Model() as m, Service() as s:
        draft=m.profile()
        m.metadata={'demo-a':{'limit':{'context':65536,'output':16384},
            'capabilities':{'reasoning':{'supported':True,'effort':['low','high']}}},
            'demo-b':{'context_window':32768,'max_output_tokens':4096,'reasoning':False}}
        params=s('models.discover',draft)['parameters']
        assert params['demo-a']==dict(context=65536,output=16384,reasoning=True,efforts=['low','high'])
        params['demo-b']['manual']={'effort':'low'}
        s('models',dict(draft,parameters=params),fail=True)
        params['demo-b'].pop('manual')
        params['demo-a']['manual']={'context':32768,'output':512,'effort':'high'}
        params['not-selected']={'output':42}
        cfg=s('models',dict(draft,parameters=params))
        params.pop('not-selected')
        assert cfg['profiles'][-1]['parameters']==params
        s.turn('超简短测试')
        assert m.records[-1]['max_tokens']==512 and m.records[-1]['reasoning_effort']=='high'
        s('models',dict(action='select',id=cfg['active'],model='demo-b'))
        s.turn('第二个模型')
        assert m.records[-1]['max_tokens']==4096 and 'reasoning_effort' not in m.records[-1]
        s('shutdown');s.process.wait(timeout=10);s.kill()
        s.start()
        assert s('snapshot')['models']['profiles'][-1]['parameters']==params
        # A public shard can be cached without ever writing a credential.
        catalog=s.folder/'data/tang-video/native/model-catalog'
        catalog.mkdir(exist_ok=True)
        entry={'id':'k3.2-flash','context_window':123456,'max_output_tokens':64000}
        (catalog/'kimi-code-plan-cn.json').write_text(encode({'time':int(time.time()*1000),'models':{entry['id']:entry}}))
        kimi=next(p for p in cfg['profiles'] if p['id']=='kimi-coding')
        info=s('models.discover',dict(kimi,catalogOnly=True))
        assert info['models']==[] and info['parameters'][entry['id']]['output']==64000
        assert info['parameters'][entry['id']]['sources']['output']=='wenpai'
        assert not s('models.discover',dict(kimi,catalogOnly=True,baseUrl=draft['baseUrl']))['parameters']
    emit(parameters=True,perModel=True,offlineCatalog=True)

if __name__=='__main__':
    model_parameters()
    discovery()
    run()
    revocation()
