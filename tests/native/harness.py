"""Headless fixtures. Always isolate provider storage, cache and workspace."""
import hashlib
import json
import os
from pathlib import Path
import select
import socket
import subprocess
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

# Standalone tools import this module without going through suite.main.
# Their assertions also protect private displays, devices and workspaces.
if not __debug__:
    raise SystemExit('原生验收需要启用断言，请关闭 Python 优化模式。')

ROOT = Path(__file__).resolve().parent.parent.parent
BIN = Path(os.environ.get("TANG_BIN", Path(os.environ.get("CARGO_TARGET_DIR", ROOT/".build/native/target")) / "release"))
RES = Path(os.environ.get("TANG_RESOURCES", ROOT/"native-dist/resources"))
FFMPEG = os.environ.get("TANG_FFMPEG", "/usr/bin/ffmpeg")
FFPROBE = os.environ.get("TANG_FFPROBE", "/usr/bin/ffprobe")

def encode(o):
    return json.dumps(o, ensure_ascii=False, default=str, separators=(',', ':'))

def emit(**v):
    print(encode(v), flush=True)

def sha(path):
    with open(path, "rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()

def isolated(path):
    home = Path(path).resolve()
    for directory in ['data','config','run','tmp','cache']:
        (home / directory).mkdir(mode=0o700,parents=True,exist_ok=True)
    return {**{k:v for k,v in os.environ.items() if k in ('PATH','LANG','TZ','LC_ALL','LD_LIBRARY_PATH','TANG_IDLE_SECONDS')},
        "HOME":str(home),"XDG_RUNTIME_DIR":str(home/'run'),"XDG_CONFIG_HOME":str(home/'config'),
        "XDG_DATA_HOME":str(home/'data'),"XDG_CACHE_HOME":str(home/'cache'),
        "DBUS_SESSION_BUS_ADDRESS":"disabled:", "TMPDIR":str(home/'tmp'),"TANG_RESOURCES":str(RES)}
def checked(cmd, **kwargs):
    return subprocess.run(list(map(str,cmd)),check=True,stdout=subprocess.PIPE,**kwargs).stdout
def ff(*args):
    return checked([FFMPEG,'-nostdin','-hide_banner','-v','error','-y',*args])

def fixture(folder,index=0,width=320,height=180,duration=2,rate=25,audio=True):
    path=folder/f'测试镜头 {index+1}.mp4'
    color=['ff3131','3155ff','3add4e','f9d23d','884ca3','49cbde','fd8f43','254750','cfd6e8','af395b','12a0de','835b2b'][index%12]
    video=f"color=c=0x{color}:s={width}x{height}:r={rate}"
    args=['-f','lavfi','-i',video,'-f','lavfi','-i',f'testsrc2=size={min(480,width//2)}x{min(320,height//2)}:rate={rate}']
    if audio:
        args += ['-f','lavfi','-i',f'sine=frequency={220+index*30}:sample_rate=48000']
    args+=['-filter_complex','[0:v][1:v]overlay=(W-w)/2:(H-h)/2','-t',str(duration),'-threads','2','-c:v','libx264','-preset','veryfast','-pix_fmt','yuv420p','-c:a','aac',path]
    ff(*args)
    return path
def frames(path):
    return json.loads(checked([FFPROBE,'-v','error','-count_frames','-show_entries','stream=codec_name,duration,nb_read_frames,width,height,avg_frame_rate','-of','json',path]))['streams']
def until(fn,test=bool,timeout=90,delay=.03):
    start=time.perf_counter()
    while True:
        value=fn()
        if test(value): return value
        if time.perf_counter()-start>timeout:
            raise TimeoutError(encode(value)[:3000])
        time.sleep(delay)

class Service:
    def __init__(self,folder=None,name='workspace',init=True,extras=None):
        self.tmp=tempfile.TemporaryDirectory(prefix='tang-test-',dir='/tmp') if folder is None else None
        self.folder=Path(folder or self.tmp.name).resolve()
        self.root=self.folder/name
        self.env={**isolated(self.folder),**(extras or {})}
        self.sock=str(self.folder/'run'/(hashlib.sha256(str(self.root).encode()).hexdigest()[:12]+'.sock'))
        self.process=None
        self.start(init)

    def start(self,init=False):
        cmd=[BIN/'tangd','--workspace',self.root,'--socket',self.sock]+(['--init'] if init else [])
        self.process=subprocess.Popen(cmd,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,env=self.env)
        if not select.select([self.process.stdout],[],[],45)[0]:
            self.kill()
            raise TimeoutError("daemon startup")
        line=self.process.stdout.readline()
        if not line:
            self.process.wait()
            raise RuntimeError('daemon not ready')
        ready=json.loads(line)
        assert ready['event']=='ready',ready
        self.info=ready['data']
        assert self.info['pid']==self.process.pid
        return self

    def raw(self,payload):
        with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as client:
            client.settimeout(300)
            client.connect(self.sock)
            client.sendall((encode(payload)+'\n').encode())
            with client.makefile("rb") as r:
                line=r.readline()
                if not line:raise RuntimeError(f"lost IPC {str(payload)[:80]}")
                return json.loads(line)
    def __call__(self,method,args=None,wait=False,operation=None,fail=False,**extra):
        payload=dict(id=17,method=method,params=args or {},wait=wait,**extra)
        if operation is not None:payload['operation']=operation
        response=self.raw(payload)
        assert response['ok']!=fail, f"{method}: {response.get('error','')}  {encode(response)[:1500]}"
        return response.get("error") if fail else response["result"]
    def production(self,ident,state='review',timeout=120):
        p=until(lambda:self.raw(dict(id=1,method='production_status',params={'id':ident},wait=True)).get('result',{}),lambda p:p['state'] not in ('running','queued','pausing'),timeout)
        assert p['state']==state,encode(p.get("error",p))[:2000]
        return p
    def turn(self,text,approve=None,**more):
        self('agent.send',dict(text=text,**more))
        state=until(lambda:self('agent.state'),lambda x:not x["busy"] or x.get("approval"))
        if approve is not None:
            assert state.get('approval'),encode(state['messages'][-2:])
            self('agent.approve',{'token':state['approval']['token'],'allow':approve})
            state=until(lambda:self('agent.state'),lambda x:not x["busy"])
        return state
    def kill(self):
        if self.process and self.process.poll() is None:
            self.process.kill()
            self.process.wait(timeout=5)
        if self.process:self.process.stdout.close()
    def close(self):
        if self.process and self.process.poll() is None:
            try:
                self('shutdown',{'interrupt':True})
                self.process.wait(timeout=16)
            finally:
                self.kill()
        if self.tmp:self.tmp.cleanup()
    def __enter__(self):
        return self
    def __exit__(self,*args):
        self.close()

class Model:
    """Local scripted streaming peer. All tooling is executed by the real daemon."""
    def __init__(self,anthropic=False):
        self.records=[]
        self.list_requests=0
        self.catalog=["demo-b","demo-a","demo-b","text-embedding-3-small"]
        self.list_status=200
        self.metadata={}
        self.errors=[]
        self.anthropic=anthropic
        self.script=[]
        self.key="local-test-value"
        self.http=ThreadingHTTPServer(('127.0.0.1',0),self.handler())
        self.thread=threading.Thread(target=self.http.serve_forever,daemon=True)
        self.thread.start()
    def profile(self):
        return dict(action="save",label="模拟模型",api="anthropic-messages" if self.anthropic else "openai-completions",
                    models="demo-a,demo-b",selected="demo-a",key=self.key,baseUrl=f"http://127.0.0.1:{self.http.server_port}/v1")
    def call(self,tool,**params):
        self.script.append((tool,params))
    def handler(model):
        class Server(BaseHTTPRequestHandler):
            def log_message(self,*args):
                pass
            def do_GET(self):
                model.list_requests+=1
                if model.anthropic:
                    valid=self.headers.get('x-api-key')==model.key and self.headers.get('anthropic-version')=='2023-06-01'
                else:
                    valid=self.headers.get('authorization')=='Bearer '+model.key
                code=model.list_status if valid else 401
                if self.path!='/v1/models':code=404
                self.send_response(code)
                if code==302:self.send_header('Location','/v1/models')
                self.send_header('Content-Type','application/json')
                self.end_headers()
                data={'data':[{'id':m,**model.metadata.get(m,{})} for m in model.catalog]} if code==200 else {'error':model.key}
                self.wfile.write(encode(data).encode())
            def do_POST(self):
                try:
                    body=json.loads(self.rfile.read(int(self.headers['Content-Length'])))
                    model.records.append(body)
                    assert model.key not in encode(body)
                    assert '/home/' not in encode(body) and '/tmp/' not in encode(body)
                    if model.anthropic:
                        assert self.path=='/v1/messages' and self.headers['x-api-key']==model.key
                    else:
                        assert self.path=='/v1/chat/completions' and self.headers['authorization']=='Bearer '+model.key
                    event=model.script.pop(0) if model.script else '收到。'
                    if callable(event):event=event(self,body)
                    if event is None:return
                    self.send_response(200)
                    self.send_header("Content-Type","text/event-stream")
                    self.end_headers()
                    def packet(o):
                        self.wfile.write(('data: '+encode(o)+'\r\n\r\n').encode())
                        self.wfile.flush()
                    key=f"call_{len(model.records)}"
                    if model.anthropic:
                        packet(dict(type="message_start",message=dict(role='assistant',content=[])))
                        if isinstance(event,tuple):
                            name,args=event
                            packet(dict(type="content_block_start",index=0,content_block=dict(type="tool_use",id=key,name=name,input={})))
                            packet(dict(type="content_block_delta",index=0,delta=dict(type='input_json_delta',partial_json=encode(args))))
                        else:
                            packet(dict(type="content_block_delta",index=0,delta=dict(type="text_delta",text=event)))
                        packet(dict(type="message_stop"))
                    else:
                        def delta(d,reason=None):
                            packet(dict(choices=[dict(index=0,delta=d,finish_reason=reason)]))
                        if isinstance(event,tuple):
                            name,args=event
                            raw=encode(args)
                            delta(dict(tool_calls=[dict(index=0,type="function",id=key,function=dict(name=name,arguments=raw[:2]))]))
                            delta(dict(tool_calls=[dict(index=0,function=dict(arguments=raw[2:]))]))
                            delta({},'tool_calls')
                        else:
                            delta(dict(content=event[:2]))
                            delta(dict(content=event[2:]))
                            delta({},'stop')
                        self.wfile.write(b'data: [DONE]\n\n')
                except (BrokenPipeError,ConnectionResetError):pass
                except Exception as e:
                    model.errors.append(repr(e))
                    raise
        return Server
    def __enter__(self):
        return self
    def __exit__(self,*args):
        self.http.shutdown()
        self.http.server_close()
        self.thread.join(2)
        assert not self.errors, self.errors

def model_pack(key):
    name=key+'.tangmodel'
    if directory:=os.getenv('TANG_MODEL_KITS'):
        return Path(directory).resolve()/name
    path=ROOT/'.build/models/packages'/name
    return path if path.is_file() else ROOT/'release/models'/name


def enable_models(service, *ids):
    """Install through public IPC in this fixture's private XDG directory."""
    for key in ('cpu', *(ids or ('clip-int8','sensevoice-int8'))):
        path=model_pack(key)
        service('runtime.model.import',dict(id=key,path=path))
        if key!='cpu':
            service('runtime.model.activate',dict(id=key))
