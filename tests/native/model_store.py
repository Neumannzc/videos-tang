"""Exercise the real model store, a range-capable mirror and daemon restarts."""
from harness import *


def test_store():
    with Service() as s:
        state=lambda:s('runtime.models')
        assert len(state()['items'])==7 and not any(x['installed'] for x in state()['items'])
        gpu=s('runtime.hardware')
        assert gpu['cpu'] and gpu['threads']>=gpu['cores']>0 and gpu['disk']['free']>0
        assert not (RES/'models').exists()
        assert 'models' not in json.loads((RES/'parts.json').read_text())
        s('runtime.model.storage',dict(action='settings',source='offline',device='cpu'))
        s('runtime.model.download',dict(id='cpu',source='github'),fail=True)
        s('runtime.model.storage',dict(action='settings',mirror='file:///tmp'),fail=True)
        s('runtime.model.import',dict(id='../base',path=model_pack('cpu')),fail=True)
        s('runtime.model.import',dict(id='clip-int8',path=model_pack('clip-int8')),fail=True)
        enable_models(s,'clip-int8')
        s('runtime.model.remove',dict(id='cpu'),fail=True)
        s('runtime.model.import',dict(id='clip-fp16',path=model_pack('clip-int8')),fail=True)
        s('runtime.model.import',dict(id='clip-fp16',path=model_pack('clip-fp16')))
        s('runtime.model.activate',dict(id='clip-fp16'))
        assert s('snapshot')['env']['local']['vision']=='clip-fp16'
        assert state()['hardware']['device']=='cpu'
        b=s('runtime.model.benchmark',dict(id='clip-fp16'))
        assert b['device']=='cpu' and len(b['result']['samples'])==3
        root=Path(state()['storage']['location'])
        file=root/'clip-int8/vocab.txt'
        with file.open('r+b') as f:
            f.write(b'bad')
        s('runtime.model.activate',dict(id='clip-int8'),fail=True)
        assert s('snapshot')['env']['local']['vision']=='clip-fp16'
        personal=root/'clip-int8/personal.txt'
        personal.write_text('keep')
        s('runtime.model.remove',dict(id='clip-int8'),fail=True)
        assert personal.read_text()=='keep'
        personal.rename(s.folder/'personal.txt')
        s('runtime.model.remove',dict(id='clip-int8'))
        assert not (root/'clip-int8').exists()
        disk=s.folder/'model disk'
        disk.mkdir()
        s('runtime.model.storage',dict(action='directory',folder=disk))
        assert not state()['storage']['weights'] and not s('snapshot')['env']['local']['vision']
        s('runtime.model.storage',dict(action='default'))
        assert s('snapshot')['env']['local']['vision']=='clip-fp16'
        s('runtime.model.remove',dict(id='clip-fp16'))
        assert not s('snapshot')['env']['local']['vision']
        s('runtime.model.remove',dict(id='cpu'))
        emit(test='store',versions=2,offline=True,checksum=True,protected=True)

def test_download():
    # Use only local fixtures. Even auto selection must use a configured source first.
    requests=[]
    class Mirror(BaseHTTPRequestHandler):
        broken=True
        delay=.012
        def log_message(self,*args):pass
        def do_GET(self):
            name=self.path.rsplit('/',1)[-1]
            if name not in ['text.onnx','vision.onnx','vocab.txt']:
                self.send_error(404)
                return
            file=mirror/name
            size=file.stat().st_size
            start=int(self.headers.get('Range','bytes=0-')[6:-1])
            requests.append((self.path,start))
            self.send_response(206 if start else 200)
            if start:
                self.send_header('Content-Range',f'bytes {start}-{size-1}/{size}')
            self.send_header('Content-Length',str(size-start))
            self.end_headers()
            try:
                with file.open('rb') as f:
                    f.seek(start)
                    while data:=f.read(262144):
                        self.wfile.write(data)
                        if self.broken:return
                        if self.delay:time.sleep(self.delay)
            except OSError:pass
    with Service() as s,ThreadingHTTPServer(('127.0.0.1',0),Mirror) as server:
        threading.Thread(target=server.serve_forever,daemon=True).start()
        s('runtime.model.import',dict(id='cpu',path=model_pack('cpu')))
        mirror=s.folder/'offline'
        import tarfile
        with tarfile.open(model_pack('clip-int8')) as arc:
            arc.extractall(mirror,filter='data')
        base='http://127.0.0.1:'+str(server.server_port)
        s('runtime.model.storage',dict(action='settings',source='custom',mirror=base+'/a'))
        def status():
            rows=s('runtime.models')['tasks']
            return rows[0] if rows else {}
        def control(action,**extra):
            s('runtime.model.control',dict(id='clip-int8',action=action,**extra))
        s('runtime.model.download',dict(id='clip-int8'))
        until(status,lambda t:t.get('state')=='failed')
        assert requests[-1][1]>0,requests
        Mirror.broken=False
        control('retry')
        until(status,lambda t:t.get('done',0)>2**20)
        control('pause')
        until(status,lambda t:t.get('state')=='paused')
        control('resume')
        until(status,lambda t:t.get('done',0)>10*2**20)
        s.kill()
        s.start()
        assert status()['state']=='paused'
        s('runtime.model.storage',dict(action='settings',mirror=base+'/b'))
        Mirror.delay=0
        control('switch',source='auto')
        result=until(status,lambda t:t.get('state') in ['done','failed'])
        assert result['state']=='done' and result['done']==result['total'],result
        assert any(name.startswith('/b/') and n>10*2**20 for name,n in requests),requests
        s('runtime.model.activate',dict(id='clip-int8'))
        s('runtime.model.storage',dict(action='clear'))
        assert s('runtime.model.storage')['storage']['cache']==0
        s('runtime.model.remove',dict(id='clip-int8'))
        Mirror.delay=.01
        s('runtime.model.download',dict(id='clip-int8'))
        until(status,lambda t:t.get('done',0)>2**20)
        control('cancel')
        until(status,lambda t:not t)
        assert s('runtime.models')['storage']['cache']==0
        server.shutdown()
        emit(test='transfer',resume=True,retry=True,cancel=True,requests=len(requests))

if __name__=='__main__':
    test_store()
    test_download()
