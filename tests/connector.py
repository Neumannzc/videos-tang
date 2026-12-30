"""Offline fixtures for the optional Bilibili integration using the bundled libraries."""
import asyncio
from datetime import datetime, timedelta
import sys
from unittest.mock import AsyncMock, patch

sys.path.insert(0,sys.argv[1])
import bridge
from bili_cli import client
from bilibili_api import Credential, search


def query(kind,**kwargs):
    return asyncio.run(bridge.query({'query':dict(kind=kind,**kwargs)}))


now=datetime.now(bridge.TZ)
def row(i,days=0):
    return dict(bvid=f'BV000000000{i}', title='<em>素材</em> '+str(i), author='示例作者',
                play='--' if i==2 else i, created=int((now-timedelta(days=days)).timestamp()))


fixtures=[row(1,3),row(2,1),row(3,12),row(2,1)]
with patch.object(client,'search_user',new=AsyncMock(return_value=[{'uname':'示例作者2','mid':1},{'uname':'示例作者','mid':2}])) as lookup, \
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
with patch.object(Credential,'check_valid',new=AsyncMock(return_value=True)):
    assert bridge.main(dict(op='status',account={'sessdata':'offline-fixture'}))
with patch.object(Credential,'check_valid',new=AsyncMock(return_value=False)):
    assert not bridge.main(dict(op='status',account={'sessdata':'offline-fixture'}))
print('offline connector OK')
