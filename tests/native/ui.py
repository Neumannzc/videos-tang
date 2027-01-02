"""GTK + WebKit acceptance helpers. Never inject events on a real desktop."""
from webdriver import *
from patterns import uid
import ctypes as ct
import traceback
OUT=Path(os.getenv('TANG_SHOTS_DIR',ROOT/'.build/native/screens'))
class X11:
    def __init__(self):
        assert os.environ.get('TANG_PRIVATE_XVFB')=='1' and os.environ.get('DISPLAY','').startswith(':')
        x=self.x=ct.CDLL('libX11.so.6')
        t=self.t=ct.CDLL('libXtst.so.6')
        P=ct.c_void_p
        U=ct.c_ulong
        C=ct.c_char_p
        L=ct.c_long
        I=ct.c_int
        for name,ret,args in [
           ('XOpenDisplay',P,[P]),('XDefaultRootWindow',U,[P]),('XInternAtom',U,[P,C,I]),
           ('XGetWindowProperty',I,[P,U,U,L,L,I,U,P,P,P,P,P]),('XQueryTree',I,[P,U,P,P,P,P]),
           ('XFree',I,[P]),('XSync',I,[P,I]),('XCloseDisplay',I,[P]),
           ('XGrabServer',I,[P]),('XUngrabServer',I,[P]),
           ('XSetInputFocus',I,[P,U,I,U]),('XRaiseWindow',I,[P,U]),('XResizeWindow',I,[P,U,I,I]),
           ('XMoveWindow',I,[P,U,I,I]),('XKeysymToKeycode',I,[P,U]),('XStringToKeysym',U,[C])]:
            func=getattr(x,name)
            func.argtypes=args;func.restype=ret
        t.XTestFakeKeyEvent.argtypes=[P,I,I,U]
        t.XTestFakeButtonEvent.argtypes=[P,I,I,U]
        t.XTestFakeMotionEvent.argtypes=[P,I,I,I,U]
        self.d=x.XOpenDisplay(None)
        assert self.d
        self.root=x.XDefaultRootWindow(self.d)
        self.title=x.XInternAtom(self.d,b'_NET_WM_NAME',0)
    def close(self):
        if self.d:self.x.XCloseDisplay(self.d);self.d=None
    def windows(self):
        # On the private Xvfb, take the window tree and its titles as a
        # single snapshot. GTK can otherwise destroy the dialog in between
        # XQueryTree and XGetWindowProperty (fatal X11 BadWindow).
        self.x.XGrabServer(self.d)
        try:
            return self._titles()
        finally:
            self.x.XUngrabServer(self.d)
            self.sync()
    def _titles(self):
        U=ct.c_ulong
        a,b=U(),U()
        n=ct.c_uint()
        kids=ct.POINTER(U)()
        ref=ct.byref
        out={}
        assert self.x.XQueryTree(self.d,self.root,ref(a),ref(b),ref(kids),ref(n))
        for i in range(n.value):
            name=ct.c_void_p()
            count,remain=U(),U()
            fmt=ct.c_int()
            if not self.x.XGetWindowProperty(self.d,kids[i],self.title,0,255,0,0,ref(a),ref(fmt),ref(count),ref(remain),ref(name)) and name:
                out[kids[i]]=ct.string_at(name,count.value).decode('utf8',errors='replace')
                self.x.XFree(name)
        if kids:self.x.XFree(kids)
        return out
    def get(self,text='棠剪 · 视频工作台',timeout=6):
        def find():
            return next((k for k,v in self.windows().items() if text in v),None)
        try:return until(find,timeout=timeout)
        except Exception:raise AssertionError([text,self.windows()])
    def size(self,width,height):
        k=self.get()
        self.x.XMoveWindow(self.d,k,0,0)
        self.x.XResizeWindow(self.d,k,width,height)
        self.sync()
    def sync(self):
        self.x.XSync(self.d,False)
    def focus(self,k=None):
        if k is None:k=self.get()
        self.x.XRaiseWindow(self.d,k)
        self.x.XSetInputFocus(self.d,k,2,0)
        self.sync()
    def key_event(self,key,down):
        v=ord(key) if len(key)==1 else self.x.XStringToKeysym(key.encode())
        code=self.x.XKeysymToKeycode(self.d,v)
        assert code,key
        self.t.XTestFakeKeyEvent(self.d,code,int(down),1)
    def key(self,*keys):
        for key in keys:self.key_event(key,True)
        for key in reversed(keys):self.key_event(key,False)
        self.sync()
    def move(self,x,y):
        self.t.XTestFakeMotionEvent(self.d,-1,int(x),int(y),0)
        self.sync()
    def press(self,down):
        self.t.XTestFakeButtonEvent(self.d,1,int(down),0)
        self.sync()
    def path(self,title,file,save=False):
        path=str(file)
        assert path.isascii() and path.startswith('/tmp/tang')
        k=self.get(title)
        time.sleep(.32)
        self.focus(k)
        if not save:self.key('Control_L','l')
        time.sleep(.13)
        self.key('Control_L','a')
        for c in path:
            if c=='_':self.key('Shift_L','-')
            elif c.isupper():self.key('Shift_L',c.lower())
            else:self.key(c)
        time.sleep(.25)
        self.key('Return')
        if Path(file).is_dir():
            time.sleep(.55)
            if k in self.windows():
                self.focus(k)
                self.key('Return')
        until(lambda:k not in self.windows(),timeout=7)
        self.focus()
class UI(Browser):
    def __init__(self,*a,**kw):
        self.x=None
        super().__init__(*a,**kw)
        self.x=X11()
        self.bind_document()
    def bind_document(self):
        self.wait('window.tang?.native && document.body?.innerText.length>0')
        self.js("""
          window.testErrors=[]
          addEventListener("error",e=>{if(e.message)testErrors.push(e.message)})
          addEventListener("unhandledrejection",e=>testErrors.push(String(e.reason)))
          window.query=(sel,n=0)=>[...document.querySelectorAll(sel)].filter(v=>v.getClientRects().length)[n]
          window.btn=(text,scope='body',n=0)=>[...document.querySelectorAll(scope+' button')].filter(v=>v.getClientRects().length && [v.innerText,v.getAttribute('title'),v.getAttribute('aria-label')].some(x=>x?.trim()===text))[n]
        """)
        self.wait('document.querySelector(".welcome button,.make-home,[data-app=library]:enabled")!=null')
    def close(self):
        if self.x:self.x.close()
        super().close()
    def __exit__(self,t,v,b):
        if t:
            try:
                emit(screen=self.text()[-920:],errors=self.js('return testErrors'),windows=self.x.windows())
                self.shot('error')
            except Exception:pass
        super().__exit__(t,v,b)
    def shot(self,name):
        OUT.mkdir(parents=True,exist_ok=True)
        time.sleep(.25)
        self.snap(OUT/(name+'.png'))
    def ready(self):
        self.see('[data-app=library]:enabled')
        return self.api('snapshot')
    def see(self,sel,timeout=20):
        self.wait('!!query(arguments[0])',sel,timeout=timeout)
    def gone(self,sel,timeout=10):
        self.wait('!query(arguments[0])',sel,timeout=timeout)
    def has(self,text,timeout=20):
        self.wait('document.body.innerText.includes(arguments[0])',text,timeout=timeout)
    def select(self,sel,value,n=0):
        self.see(sel)
        self.js("""
          const el=query(arguments[0],arguments[2])
          el.focus()
          Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el),'value').set.call(el,arguments[1])
          el.dispatchEvent(new Event('input',{bubbles:true}));el.dispatchEvent(new Event('change',{bubbles:true}))
        """,sel,str(value),n)
    def label(self,name,value):
        self.select('[aria-label="'+name+'"]',value)
    def value(self,name):
        return self.js('return query(arguments[0])?.value','[aria-label="'+name+'"]')
    def click(self,sel,n=0):
        self.wait('((v)=>{if(!v||v.disabled)return false;v.scrollIntoView({block:"nearest"});v.click();return true})(query(...arguments))',sel,n,timeout=20)
    def interleave_checks(self,first,second):
        # Let the second option commit while the first click is still in
        # capture. Neither action may be lost when React updates the inputs.
        self.js("""
          const a=query(arguments[0]), b=query(arguments[1])
          if(!a||!b||a.disabled||b.disabled)throw Error('missing checkbox')
          window.addEventListener('click',()=>b.click(),{capture:true,once:true})
          a.click()
        """,first,second)
    def button(self,name,scope='body',n=0,timeout=20):
        try:self.wait('((v)=>{if(!v||v.disabled)return false;v.scrollIntoView({block:"nearest"});v.click();return true})(btn(...arguments))',name,scope,n,timeout=timeout)
        except Exception:
            emit(waiting=name,scope=scope)
            raise
    def dock(self,name):
        self.click('[data-app="'+name+'"]')
    def dismiss(self,app):
        self.button('关闭窗口','.'+app+'-frame')
        self.gone('.'+app+'-frame')
    def size(self,w,h):
        self.x.size(w,h)
        self.wait('innerWidth===arguments[0] && innerHeight===arguments[1]',w,h,timeout=4)
        time.sleep(.28)
    def layout(self,sel,overflow=True):
        result=self.js("""return [...document.querySelectorAll(arguments[0])].filter(el=>el.getClientRects().length).map(el=>{
          const {x,y,width,height}=el.getBoundingClientRect()
          return [el.className,x,y,x+width,y+height,el.scrollWidth-el.clientWidth,innerWidth,innerHeight]
        })""",sel)
        assert result,sel
        for name,x,y,r,b,extra,width,height in result:
            assert x>=-1 and y>=-1 and r<=width+1 and b<=height+1 and (not overflow or extra<=2),result
    def clean(self):
        problems=self.js('return testErrors')
        assert problems==[],problems
    def done(self):
        self.clean();self.quit_ui()
    def choose(self,method,args,title,file,save=False):
        self.js('window.chosen=null;tang.call(arguments[0],arguments[1]).then(value=>window.chosen={value},e=>window.chosen={error:String(e)})',method,args)
        self.x.path(title,file,save)
        self.wait('window.chosen!==null',timeout=60)
        v=self.js('return window.chosen')
        assert 'error' not in v,v
        return v.get('value')
    def deny(self,method,args):
        try:self.api(method,args)
        except RuntimeError as e:return str(e)
        raise AssertionError(method+' should not be available')
    def drag(self,sel,dx,dy,n=0,xf=.5,yf=.5):
        self.see(sel)
        # Finding a mounted clip does not imply the clip is visible. A selected
        # audio track can leave the first video track above the sticky ruler.
        self.js("""const el=query(arguments[0],arguments[1]), row=el.closest('.rail-row')
          if(!row)return
          const area=row.closest('.rail-scroll'),r=el.getBoundingClientRect()
          const top=area.querySelector('.rail-ruler').getBoundingClientRect().bottom
          if(r.top<top||r.bottom>area.getBoundingClientRect().bottom)
            area.scrollTop+=r.top-top-2""",sel,n)
        self.wait("""((el)=>{
          if(!el)return false
          if(!el.closest('.rail-row'))return true
          const r=el.getBoundingClientRect()
          return el.contains(document.elementFromPoint(r.x+r.width*arguments[2],r.y+r.height*arguments[3]))
        })(query(arguments[0],arguments[1]))""",sel,n,xf,yf,timeout=4)
        x,y=self.js("""const el=query(arguments[0],arguments[1])
           const r=el.getBoundingClientRect();return [r.x+r.width*arguments[2],r.y+r.height*arguments[3]]""",sel,n,xf,yf)
        self.x.focus()
        self.x.move(x,y)
        time.sleep(.13)
        self.x.press(True)
        time.sleep(.06)
        try:
            self.x.move(x+dx*.04,y+dy*.04)
            time.sleep(.08)
            for i in range(1,12):
                self.x.move(x+dx*i/11,y+dy*i/11)
                time.sleep(.022)
            if abs(dy)>200:
                for a in (1,-1,0):
                    self.x.move(x+dx+a,y+dy)
                    time.sleep(.055)
            time.sleep(.11)
        finally:self.x.press(False)
        time.sleep(.14)
