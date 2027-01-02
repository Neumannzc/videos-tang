"""Tauri/Wry integration driver for private Xvfb and Weston test sessions."""
from harness import *
from urllib.request import Request,build_opener,ProxyHandler
from urllib.error import HTTPError,URLError
import base64,signal
http=build_opener(ProxyHandler({}))

class Browser:
    def __init__(self,folder,root=None,init=False,args=None,environment=None):
        self.folder=Path(folder)
        self.env=isolated(folder)
        for k in ['DISPLAY','XAUTHORITY','GDK_BACKEND','WAYLAND_DISPLAY','XDG_SESSION_TYPE',
            'GST_DEBUG','GST_DEBUG_NO_COLOR','WEBKIT_GST_USE_PLAYBIN3','WEBKIT_GST_DISABLE_GL_SINK','XDG_CURRENT_DESKTOP','WEBKIT_DISABLE_DMABUF_RENDERER','LIBGL_ALWAYS_SOFTWARE','LANG','PULSE_SERVER']:
            if k in os.environ:self.env[k]=os.environ[k]
        self.env.update(GSETTINGS_BACKEND="memory",TAURI_WEBVIEW_AUTOMATION="true",NO_AT_BRIDGE="1",TANG_IDLE_SECONDS="5",
                        DBUS_SESSION_BUS_ADDRESS="unix:path=/nonexistent/test-dbus",LANG='C.UTF-8',LC_ALL='C.UTF-8')
        self.env.update(environment or {})
        self.session=None
        with socket.socket() as sock:
            sock.bind(('127.0.0.1',0))
            port=sock.getsockname()[1]
        self.base=f'http://127.0.0.1:{port}'
        # The driver owns a private process group for normal teardown. If the
        # test runner dies first, that group won't receive its termination
        # signal. Ask the kernel to end the driver with its parent as well.
        self.proc=subprocess.Popen(['setpriv','--pdeathsig','TERM','--',
                                    'WebKitWebDriver','--host=127.0.0.1','--port='+str(port)],
                                    stdin=subprocess.DEVNULL,env=self.env,start_new_session=True)
        try:
            self.wait_for_driver()
            opts={'binary':str(BIN/'tang-video'),'args':list(map(str,([*(['--workspace',root] if root else []),*(['--init'] if init else []),*(args or [])])))}
            caps={'alwaysMatch':{'webkitgtk:browserOptions':opts}}
            value=self.request('/session',dict(capabilities=caps),timeout=25)
            self.session='/session/'+value['sessionId']
            self.post('/timeouts',script=120000,implicit=0,pageLoad=60000)
        except Exception:
            self.close()
            raise
    def wait_for_driver(self):
        for _ in range(100):
            if self.proc.poll() is not None:raise RuntimeError('webdriver unavailable')
            try:
                if self.request('/status',timeout=.5):return
            except (TimeoutError,URLError):time.sleep(.05)
        raise TimeoutError('driver handshake')
    def request(self,path,data=None,method=None,timeout=130):
        raw=None if data is None else encode(data).encode()
        q=Request(self.base+path,raw,headers={'Content-Type':'application/json'},method=method)
        try:
            with http.open(q,timeout=timeout) as resp:
                return json.load(resp)['value']
        except HTTPError as ex:
            raise RuntimeError(ex.read().decode()[:2000]) from ex
    def post(self,path,**data):
        return self.request(self.session+path,data,timeout=18 if path=='/execute/sync' else 130)
    def js(self,source,*args):
        return self.post('/execute/sync',script=source,args=args)
    def async_js(self,source,*args):
        out=self.post('/execute/async',script="""
            const cb=arguments[arguments.length-1]
            Promise.resolve().then(async()=>{"""+source+"""}).then(result=>cb({result}),err=>cb({error:String(err)}))
            """,args=args)
        if out.get('error'):raise RuntimeError(out['error'])
        return out.get('result')
    def api(self,method,params=None):
        return self.async_js("return await window.tang.call(arguments[0],arguments[1])",method,params or {})
    def open_asset(self,selector='.open-asset'):
        self.wait('!!document.querySelector(arguments[0])',selector)
        self.js('''const el=document.querySelector(arguments[0])
            el.click()
            if(el.isConnected)el.dispatchEvent(new MouseEvent('dblclick',{bubbles:true,detail:2}))''',selector)
    def text(self):
        return self.js("return document.body?.innerText || ''")
    def wait(self,script,*args,timeout=30):
        return until(lambda:self.js('return ('+script+')',*args),timeout=timeout,delay=.05)
    def snap(self,path):
        Path(path).write_bytes(base64.b64decode(self.request(self.session+'/screenshot')))
    def quit_ui(self):
        self.js("setTimeout(()=>window.tang.call('window',{action:'close'}),80)")
        for _ in range(100):
            time.sleep(.05)
            try:
                if not self.request(self.session+'/window/handles',timeout=2):return
            except RuntimeError as ex:
                if any(x in str(ex).lower() for x in ('session','window','terminated','closed')):return
                raise
        raise AssertionError("desktop did not exit")
    def close(self):
        if self.session:
            try:self.request(self.session,method='DELETE',timeout=4)
            except (RuntimeError,URLError,TimeoutError):pass
        try:
            os.killpg(self.proc.pid,signal.SIGTERM)
            self.proc.wait(timeout=5)
        except ProcessLookupError:pass
        except subprocess.TimeoutExpired:
            os.killpg(self.proc.pid,signal.SIGKILL);self.proc.wait()
    def __enter__(self):return self
    def __exit__(self,*args):self.close()

def smoke():
    with tempfile.TemporaryDirectory(dir='/tmp',prefix='tang-gui-') as tmp:
        buf=Path(tmp)
        with Service(buf) as s:
            asset=s("import_assets",dict(files=[fixture(buf,width=640,height=360,duration=4)]),True)[0]['asset']
            s('shutdown')
            s.process.wait(10)
            with Browser(buf,s.root) as w:
                w.wait('window.tang && document.body?.innerText.length>0')
                time.sleep(.7)
                emit(url=w.js("return location.href"),screen=w.text()[:320],title=w.js("return document.title"))
                sh=w.api('snapshot')
                assert sh['lib']['id']==s.info['workspace'],sh.get('problem')
                emit(lib=sh['lib']['totals'])
                state=w.async_js("""
                  let el=document.createElement('video')
                  el.muted=true;el.playsInline=true;el.preload='auto'
                  el.style='position:fixed;inset:10px;width:640px;height:360px;z-index:99999'
                  document.body.append(el)
                  window.videoTest=el
                  let events=[]
                  for(const e of ['canplay','playing','loadeddata','loadedmetadata','seeking','seeked','error','ended'])el.addEventListener(e,()=>events.push(e))
                  el.src=window.tang.url('file',arguments[0])
                  const outcome=await Promise.race([el.play().then(()=>'playing').catch(String),new Promise(ok=>setTimeout(()=>ok('timeout'),6000))])
                  await new Promise(ok=>setTimeout(ok,500))
                  const thumb=new Image();thumb.src=window.tang.url('thumb',arguments[0])
                  try{await thumb.decode()}catch{}
                  return {outcome,events,ready:el.readyState,width:el.videoWidth,height:el.videoHeight,at:el.currentTime,error:el.error?.message,thumb:thumb.naturalWidth}
                """,asset)
                emit(playback=state)
                assert state['at']>0 and state['thumb']>0,state
                w.js("videoTest.pause();videoTest.currentTime=2")
                w.wait("!videoTest.seeking && Math.abs(videoTest.currentTime-2)<0.05",timeout=6)
                emit(seek=w.js("return videoTest.currentTime"))
                w.quit_ui()
                emit(closed=True)
if __name__=="__main__":smoke()
