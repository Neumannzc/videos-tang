"""Index changes, rename cycles, lost files, exact identities and old directories."""
from patterns import *
import sqlite3,shutil
def media(s):
    return {v['id']:v for v in s('snapshot')['lib']['assets']}
def path(s,a):
    return s.root/a['file']
def rawdir(s):return s.root/'videos-materials'
def scan(s):return s('scan',{},True)
def moves():
    with Service() as s:
        group=s('project',dict(op='create',name='引用'))
        root=rawdir(s)
        source=[fixture(s.folder,i) for i in range(4)]
        longest=max(f.stat().st_size for f in source)
        for f in source:
            with f.open('ab') as out:out.write(bytes(longest-f.stat().st_size))
        files=[root/(k+'.mp4') for k in 'ABCZ']
        a,b,c,z=files
        for target,src in zip(files[:3],source):shutil.copyfile(src,target)
        assert scan(s)['added']==3
        before=media(s)
        for k in before:s("project",dict(id=group,asset=k,op='add'))
        f=film();assets=sorted(before.values(),key=lambda a:a['file'])
        for i,row in enumerate(assets):item(f,row,start=i*1000)
        original=s('studio.create',dict(film=f))
        a.rename(z);b.rename(a);c.rename(b);z.rename(c)
        for row in before.values():
            ns=int(row['stamp']*1000000);os.utime(path(s,row),ns=(ns,ns))
        result=scan(s)
        assert result['relinked']==3 and result['offline']==0,result
        after=media(s)
        assert all(after[k]['file']!=before[k]['file'] and sha(path(s,after[k]))==before[k]['sha'] for k in before)
        b.rename(z);a.rename(b);shutil.copyfile(source[3],a)
        dest=s.folder/'外接盘';dest.mkdir()
        copied=Path(s('backup',dict(folder=dest),True)['path'])
        with Service(s.folder/'new',name=copied,init=False) as clone:
            updated=media(clone)
            assert len(updated)==4 and all(sha(path(clone,updated[k]))==before[k]['sha'] for k in before)
            assert len(clone('library_search',dict(project=group)))==3
            assert clone('studio.open',dict(id=original['id']))==original
        data=s('snapshot')['lib']
        v=next(iter(before))
        s('asset',dict(id=v,op='favorite'))
        changed=s('snapshot',dict(token=data['token']))['lib']
        assert not changed['assets'] and len(changed['delta']['changed'])==1
        assert changed['delta']['changed'][0]['asset']['favorite']
        assert len(s('snapshot',dict(token='other'))['lib']['assets'])==4
        s('asset',dict(id=v,op='rename',title='重命名',category='分类',sub='子类'))
        current=media(s)[v]
        assert current['topic']=='分类' and current['sub']=='子类'
        s('asset',dict(id=v,op='rename',title='../离开',category='分类'),fail=True)
        moved=path(s,current).rename(s.folder/'遗失.mp4')
        until(lambda:media(s)[v].get('missing'),timeout=5)
        s('asset',dict(id=v,op='forget'),fail=True)
        wrong=source[3]
        shutil.copyfile(wrong,path(s,current))
        s('reconnect',dict(id=v,file=path(s,current)),fail=True)
        s('reconnect',dict(id=v,file=moved))
        fresh=media(s)[v]
        assert fresh['file']!=current['file'] and sha(path(s,current))==sha(wrong)
        assert sha(path(s,fresh))==current['sha']
        s('asset',dict(op='trash',id=v))
        s('trash.purge',dict(id=v,trashed=media(s)[v]['trashed']),fail=True)
        s('project',dict(op='remove',asset=v,id=group))
        s('trash.purge',dict(id=v,trashed=media(s)[v]['trashed']),fail=True)
        s('asset',dict(op='restore',id=v))
        s('project',dict(op='rename',id=group,name="项目改名"))
        s('project',dict(op='delete',id=group))
        assert not s('snapshot')['lib']['projects']
        emit(step='cycle',sameSize=longest,renamed=3,chain=True,originals=3,filesAfter=4,project=True,delta=True,offline=True,reconnect=True)
def duplicate():
    with Service() as s:
        a=fixture(s.folder)
        root=rawdir(s)
        bv='BV0000000001'
        plain=root/'本地.mp4'
        x,y,z=[root/f'{bv}_p{i} - 作品.mp4' for i in (1,2,3)]
        for f in (plain,x,y):shutil.copyfile(a,f)
        assert scan(s)['added']==3
        byPage={v.get('page',0):v for v in media(s).values()}
        assert set(byPage)=={0,1,2}
        plain.unlink()
        assert s('import_assets',dict(files=[a]),True)[0]['asset'] in [byPage[1]['id'],byPage[2]['id']]
        x.unlink()
        new=y.rename(root/f'{bv}_p2 - 改名.mp4')
        assert scan(s)['offline']==2
        assert len(media(s))==3 and path(s,media(s)[byPage[2]['id']])==new
        shutil.copyfile(a,z)
        assert scan(s)['added']==1
        page3=next(r for r in media(s).values() if r.get('page')==3)
        assert len(media(s))==4 and page3['origin']==f'B站:{bv}:3'
        for n in (0,1):s('asset',dict(op='forget',id=byPage[n]['id']))
        s('asset',dict(op='trash',id=page3['id']))
        tomb=media(s)[page3['id']]['trashed']
        trash=s.root/'.tang-workspace/trash'/(page3['id']+'.mp4')
        copy=trash.rename(s.folder/'移走的片段.mp4')
        shutil.copyfile(fixture(s.folder,4),z)
        scan(s)
        s('reconnect',dict(id=page3['id'],file=z),fail=True)
        s('reconnect',dict(id=page3['id'],file=copy))
        assert sha(trash)==sha(a) and tomb==media(s)[page3['id']]['trashed']
        s('asset',dict(op='restore',id=page3['id']))
        assert sha(z)!=sha(a) and path(s,media(s)[page3['id']])!=z
        s('asset',dict(op='trash',id=page3['id']))
        s('trash.purge',dict(id=page3['id'],trashed=tomb),fail=True)
        before=media(s)[page3['id']]['trashed']
        trash.write_bytes(bytes(trash.stat().st_size))
        s('trash.purge',dict(id=page3['id'],trashed=before),fail=True)
        shutil.copyfile(a,trash);scan(s)
        s('trash.purge',dict(id=page3['id'],trashed=before))
        assert not trash.exists() and page3['id'] not in media(s) and copy.exists()
        emit(step='identities',partPreserved=True,newPartIndependent=True,trashReconnect=True,trashPurge=True)
def legacy():
    with Service() as s:
        old=s.folder/'历史工作台'
        src=old/'bilibili-materials'
        root=src/'视频';root.mkdir(parents=True)
        raw=fixture(s.folder,1).rename(root/'作品.mp4')
        kit=old/'materials'
        db=kit/'.clip/data/library.sqlite3';db.parent.mkdir(parents=True)
        folder=kit/'城市'/'片头';folder.mkdir(parents=True)
        clip=fixture(s.folder,3).rename(folder/'片段.mp4')
        idx=src/'索引.jsonl'
        row=dict(path='视频/作品.mp4',bvid='BV0000000011',page=2,topic='城市',title='开场',author='作者')
        idx.write_text(encode(row)+'\n')
        # The original web library prefixes its JSON assignment with a comment.
        # The part-specific notes have different fields from the base record.
        assets=src/'assets';assets.mkdir()
        key=row['bvid']+':2'
        extras={key:dict(comments=[dict(name='读者',text='第二段')],note=dict(point='起点',clips=[[2,'街道']]))}
        notes=assets/'notes.js'
        notes.write_text('\ufeff// BV = 作品号，分 P 使用冒号。\r\nconst extras = '+encode(extras)+';\n')
        (assets/'videos.js').write_text('/* 旧列表 */\nconst catalog = '+encode([dict(key=key,description='素材说明')])+';\n')
        with sqlite3.connect(db) as con:
            con.execute("CREATE TABLE clips(id TEXT,deleted INTEGER,cat TEXT, sub TEXT,name TEXT,source TEXT,start INT,end INT,cleanup TEXT)")
            con.execute("INSERT INTO clips VALUES('01',NULL,'城市','片头','片段',?,100,1010,?)",(str(raw),encode(dict(mode="original",boxes=[]))))
        def preview():return s('legacy',dict(root=old))
        def migrate(prev):return s('migration',dict(signature=prev['signature']),True)
        prev=preview()
        assert len(prev['files'])==2,prev
        idx.write_text(encode(dict(row,title='重命名'))+'\n')
        s('migration',dict(signature=prev['signature']),True,fail=True)
        assert not media(s)
        report=migrate(preview())
        assert not report['skipped'],report
        assert (Path(report['path'])/'before.sqlite').exists()
        current=media(s)
        assert len(current)==2
        a=next(it for it in current.values() if it['kind']=='raw')
        b=next(it for it in current.values() if it['kind']=='clip')
        assert a['title']=='重命名' and a['page']==2 and a['author']=='作者'
        assert a['note']=='起点\n\n2 秒 · 街道' and a['comments']==extras[key]['comments']
        assert a['description']=='素材说明'
        assert b['clip']['source']==a['id'] and b['clip']['start']==100 and b['sub']=='片头',b
        idx.write_text(encode(dict(row,title='重命名',page='2'))+'\n')
        assert not preview()['issues']
        assert not migrate(preview())['skipped'] and len(media(s))==2
        saved_notes=notes.read_bytes()
        notes.write_text('const extras = readNotes();\n')
        bad=preview()
        assert any('notes.js' in warning for warning in bad['issues'])
        notes.write_bytes(saved_notes)
        s('migration',dict(signature=bad['signature']),True,fail=True)
        original=sha(raw)
        shutil.copyfile(fixture(s.folder,2),raw)
        other=fixture(s.folder,5).rename(folder/'第二段.mp4')
        with sqlite3.connect(db) as con:
            con.execute("INSERT INTO clips VALUES('02',NULL,'城市','片头','第二段',?,10,1100,'{}')",(str(raw),))
        stale=migrate(preview())
        assert stale['skipped']==1 and sha(path(s,a))==original and len(media(s))==3,stale
        newest=next(x for x in media(s).values() if x['title']=='第二段')
        assert not newest.get('clip') and clip.exists() and other.exists()
        emit(step='legacy',changedPreviewBlocked=True,source=True,versionsSeparated=True,reimport=True,
             notesAndComments=True,malformedExtrasReported=True)
def pages():
    from catalog_scale import PROJECT,execute,identity,seed
    with Service() as s:
        seed(s,730)
        results=execute(s,730,False)
        # Same timestamp, different rowids. Removed and offline records must
        # not consume page slots, even when the SQL query has already started.
        with sqlite3.connect(s.root/'.tang-workspace/index.sqlite') as db:
            db.execute('UPDATE assets SET trashed=1 WHERE id=?',(identity(730),))
            for n,flag in [(728,'missing'),(727,'hashMismatch')]:
                db.execute("UPDATE assets SET data=json_set(data,?,json('true')) WHERE id=?",('$.'+flag,identity(n)))
            db.execute("UPDATE assets SET data=json_set(data,'$.title','Été à Paris') WHERE id=?",(identity(720),))
        db.close()
        (rawdir(s)/'729.mp4').rename(s.folder/'offline.mp4')
        def query(**params):
            return [int(v['id'],16) for v in s('library_search',params)]
        assert query(limit=3)==[726,725,724]
        assert query(limit=3,offset=3)==[723,722,721]
        assert query(project=PROJECT,limit=4)==[726,724,722,720]
        assert query(project=PROJECT,limit=1,offset=3)==[720]
        assert query(keyword='ÉTÉ À')==[720]
        assert query(ids=[])==[] and query(ids=[identity(729)])==[]
        assert query(kind='clip')==[]
        assert query(ids=[identity(i) for i in (723,724,729,730,727,728)])==[724,723]
        emit(step='pages',rows=730,expired=4,stableOrder=True,unicode=True,checks=len(results))

if __name__=='__main__':
    pages()
    moves()
    duplicate()
    legacy()
