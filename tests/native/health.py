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
if __name__=='__main__':
    run()
    revocation()
