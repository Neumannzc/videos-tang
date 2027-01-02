"""Offline fixtures for the optional Bilibili integration using the bundled libraries."""
import asyncio
from datetime import datetime, timedelta
import argparse
from pathlib import Path
import sys
from unittest.mock import AsyncMock, patch

sys.path.insert(0,sys.argv[1])
import bridge
from bili_cli import client
from bilibili_api import Credential, comment, search


def query(kind,**kwargs):
    return asyncio.run(bridge.query({'query':dict(kind=kind,**kwargs)}))


now=datetime.now(bridge.TZ)
def row(i,days=0):
    return dict(bvid=f'BV000000000{i}', title='<em>素材</em> '+str(i), author='示例作者',
                play='--' if i==2 else i, created=int((now-timedelta(days=days)).timestamp()))


fixtures=[row(1,3),row(2,1),row(3,12),row(2,1)]
with patch.object(client,'search_user',new=AsyncMock(return_value=[None,{},dict(uname='示例作者'),
        {'uname':'示例作者2','mid':1},{'uname':'示例作者','mid':2}])) as lookup, \
        patch.object(client,'get_user_videos',new=AsyncMock(return_value=fixtures)) as videos:
    result=query('author',query='示例作者',days=7,order='latest',limit=20)
    assert len(result)==2
    assert all(t['author']=='示例作者' and '<' not in t['title'] for t in result)
    assert next(t for t in result if t['bvid'].endswith('2'))['views']==0
    videos.assert_awaited_once_with(2,count=20,credential=None)
    assert query('author',query='12345',limit=1)[0]['bvid']==fixtures[0]['bvid']
    assert lookup.await_count==1
    try:
        query('author',query='示例',limit=2)
        raise AssertionError('should require exact match')
    except ValueError as exc:
        assert '精确匹配' in str(exc)
with patch.object(search,'search_by_type',new=AsyncMock(return_value={'result':fixtures})):
    r=query('keyword',query='空镜',days=7,order='latest')
    assert [t['bvid'][-1] for t in r]==['2','1']
    r=query('keyword',query='空镜',order='views')
    assert [t['bvid'][-1] for t in r]==['3','1','2']

# Missing metrics and unusable dates should not discard the whole page.
partial=[None,{'bvid':None},dict(row(1),pubdate='--'),dict(row(2),pubdate=int(now.timestamp())),
         dict(row(3),pubdate=10**30),dict(row(4),pubdate=int(now.timestamp())-120)]
with patch.object(search,'search_by_type',new=AsyncMock(return_value={'result':partial,'numPages':'--'})) as fetch:
    r=query('keyword',query='空镜',days=7,order='latest')
    assert [(t['bvid'][-1],t['views']) for t in r]==[('2',0),('4',4)],r
    # Exercise the independent catalog helper against the same offline response.
    sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'bilibili-materials/.agents/skills/bilibili/scripts'))
    import library
    args=argparse.Namespace(words=['空镜'],days=7,pages=2,limit=5,order='latest')
    fetch.reset_mock()
    with patch.object(library,'current',return_value={}),patch.object(library,'emit') as output:
        assert asyncio.run(library.search_videos(args))==0
        fetch.assert_awaited_once()
        results=output.call_args.args[0]['results']
        assert [(t['bvid'][-1],t['views']) for t in results]==[('2',0),('4',4)],results
        fetch.return_value={'result':1}
        assert asyncio.run(library.search_videos(args))==1
        assert output.call_args.args[0]['errors'][0][:2]==['空镜',1]

detail=dict(row(1),pages=[{},None,dict(page=2,part='第二集')])
with patch.object(client,'get_video_info',new=AsyncMock(return_value=detail)), \
        patch.object(comment,'get_comments',new=AsyncMock(return_value={'replies':[]})):
    info,=query('detail',query=detail['bvid']+':2')
    assert info['pages']==[dict(page=2,title='第二集')]
    assert info['page']==2
    try:
        query('detail',query=fixtures[1]['bvid'])
        raise AssertionError('mismatched work should not be shown')
    except ValueError as exc:
        assert 'BV' in str(exc)
with patch.object(Credential,'check_valid',new=AsyncMock(return_value=True)):
    assert bridge.main(dict(op='status',account={'sessdata':'offline-fixture'}))
with patch.object(Credential,'check_valid',new=AsyncMock(return_value=False)):
    assert not bridge.main(dict(op='status',account={'sessdata':'offline-fixture'}))
print('offline connector OK')
