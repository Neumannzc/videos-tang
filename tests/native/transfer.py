"""Use the shipped private runtime for real yt-dlp muxing. The only server is
a loopback HTTP peer with two local test streams. No cookies or network."""
from sites import *
import shutil,sqlite3

def libraries(s):
    env=s('snapshot')['env']
    paths={i['part']:Path(i['path']) for i in env['health'] if i.get('path')}
    python=paths['python']/'bin/python3.12'
    settings=dict(s.env,PYTHONDONTWRITEBYTECODE='1',PYTHONPATH=os.pathsep.join(str(paths[k]) for k in ('base','bili')),TANG_PACKAGES=str(paths['base']),TANG_BILI=str(paths['bili']),
        PATH=str(paths['media'])+':/usr/bin:/bin',LD_LIBRARY_PATH=str(paths['media']/'lib'))
    checked([python,'-B','-I',ROOT/'tests/connector.py',RES/'connectors'],env=settings)
    checked([python,'-B','-I','-c',
      'import sys,runpy; sys.path[:0]=sys.argv[1:];sys.argv=["test_download.py"];runpy.run_path("test_download.py",run_name="__main__")',
      ROOT/'dowloud-materials',paths['base'],paths['bili']],env=settings,cwd=ROOT/'dowloud-materials')
    emit(privatePython=True,biliParser=True,standalone=True)

def transfer():
    with site() as (s,p),Model() as m:
        a=fixture(s.folder,3,duration=2.4)
        source=s.folder
        ff('-i',a,'-an','-c:v','copy',source/'video.mp4','-vn','-c:a','copy',source/'audio.m4a')
        streams=[]
        class Server(BaseHTTPRequestHandler):
            def log_message(self,*args):pass
            def do_GET(self):
                if self.path not in ['/video.mp4','/audio.m4a']:self.send_error(404);return
                streams.append(self.path)
                body=(source/self.path[1:]).read_bytes()
                self.send_response(200)
                self.send_header('Content-Type','audio/mp4' if self.path.endswith('.m4a') else 'video/mp4')
                self.send_header('Content-Length',str(len(body)))
                self.end_headers();self.wfile.write(body)
        peer=ThreadingHTTPServer(('127.0.0.1',0),Server)
        thread=threading.Thread(target=peer.serve_forever,daemon=True);thread.start()
        try:
            p.cfg['port']=peer.server_port;p.save()
            key=link(14,2)
            job=s('submit_download',dict(links=[key],category='旅行'),True)[0]
            assert job['state']=='done' and 'BV0000000014_p2' in job['path']
            assert len(frames(job['path']))==2
            s('models',m.profile())
            m.call('submit_download',links=[link(15)])
            state=s.turn('请下载 '+link(15),confirmAI=False)
            r=state['messages'][-2];assert r['role']=='tool',r
            batch=s('task_status',dict(id=r['jobs'][0]))[0]['batch']
            finished=finish(s,batch)
            assert finished[0]['state']=='done',finished
            library=s('snapshot')['lib']['assets']
            assert len(library)==2 and library[0]['sha']==library[1]['sha'] and library[0]['origin']!=library[1]['origin']
            assert streams.count('/video.mp4')==streams.count('/audio.m4a')==2,streams
            emit(transfer=streams,mux=True,manual=True,agent=True,distinctOrigins=2)
        finally:
            peer.shutdown();peer.server_close();thread.join(1)
        libraries(s)
def directory():
    with site() as (s,p):
        dest=p.folder/'普通目录';dest.mkdir()
        k=p.add(8,'目录样本',part=3)
        base=k.replace(':','_p')+' - '
        (dest/(base+'说明.txt')).write_text('sample')
        ff('-i',p.folder/p.cfg['media'][k]['asset'],'-vn','-c:a','copy',dest/(base+'伴音.m4a'))
        result=s('download',dict(folder=dest,links=[k]),True)[0]
        assert result['state']=='done' and len(frames(result['path']))==2
        assert s('download',dict(folder=dest,links=[k]),True)[0]['state']=='existing'
        assert p.trace()==[k] and not s('library_search')
        for n in ('videos-materials','person-materials','projects','exports','.tang-workspace'):
            s('submit_download',dict(folder=s.root/n,links=[k]),fail=True)
        symlink=s.folder/'别名';symlink.symlink_to(s.root/'videos-materials')
        s('download',dict(folder=symlink,links=[k]),fail=True)
        other=p.add(9,'变化的目录')
        p.cfg['failed']=[other];p.save()
        failed=s.raw(dict(method='download',params=dict(folder=dest,links=[other]),wait=True))
        assert not failed['ok']
        dest.rename(s.folder/'另存')
        dest.symlink_to(s.root/'videos-materials')
        s('retry_task',dict(id=failed['result'][0]['id']),True,fail=True)
        assert p.trace()==[k,other]
        assert not list((s.root/'videos-materials').rglob('*.mp4'))
        emit(directory=True,docsIgnored=True,audioIgnored=True,protected=5,redirectedRetryBlocked=True)
def height_limit():
    with site() as (s,p):
        dest=p.folder/'目录'
        dest.mkdir()
        for i,extra in enumerate([dict(folder=dest),{},dict(folder=dest),{}],20):
            clip=fixture(p.folder,i,width=640,height=480)
            if i>=22:
                rotated=p.folder/f'rotated-{i}.mp4'
                ff('-display_rotation:v:0','90','-i',clip,'-c','copy',rotated)
                clip=rotated
            k=p.add(i,'画质样本',clip=clip)
            params=dict(links=[k],**extra)
            out=s('download',dict(params,height=480),True)[0]
            before=sha(out['path'])
            refused=s.raw(dict(method='download',params=dict(params,height=360),wait=True))
            assert not refused['ok'] and '清晰度上限' in refused['result'][0]['message'],refused
            assert sha(out['path'])==before and p.trace().count(k)==1
            assert s('download',dict(params,height=480),True)[0]['state']=='existing'
        emit(existingHeightChecked=True,originalPreserved=True,rotated=True)

def disconnect():
    with site() as (s,p):
        slow=p.add(4,'中断')
        tail=p.add(5,'不得开始')
        p.cfg['slow']=[slow];p.save()
        pending=s('submit_download',dict(links=[slow,tail]))
        until(lambda:p.trace()==[slow])
        old=s.root.rename(s.folder/'工作盘')
        s.root.mkdir()
        assert s('cancel_batch',dict(batch=pending[0]['batch']))['offline']
        time.sleep(.5)
        assert not list(s.root.iterdir()) and p.trace()==[slow]
        s.root.rmdir();old.rename(s.root)
        jobs=finish(s,pending[0]['batch'])
        assert all(r['state']=='cancelled' for r in jobs),jobs
        v=s('create_video',dict(links=[slow],count=1,seconds=1,vision=False,resolution=540))
        until(lambda:len(p.trace())==2)
        old=s.root.rename(s.folder/'工作盘')
        assert s('control_video',dict(action='pause',id=v['id']))['offline']
        time.sleep(.5)
        assert not s.root.exists()
        old.rename(s.root)
        paused=s.production(v['id'],'paused')
        p.cfg['slow']=[];p.save()
        resumed=s('control_video',dict(action='resume',id=v['id']),True)
        assert resumed['state']=='review' and len(p.trace())==3 and tail not in p.trace()
        emit(cancelledOnDisconnect=2,pauseOnDisconnect=True,resumed=True,noReplacementWrites=True)
if __name__=='__main__':
    transfer()
    directory()
    height_limit()
    disconnect()
