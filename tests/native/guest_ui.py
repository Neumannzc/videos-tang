"""Installed WebKit view on X11 and Wayland. Read actual screenshot pixels
with only the app's private standard library and verify normal playback too."""
from webdriver import *
import struct,zlib

def pixel(path,x,y):
    data=path.read_bytes()
    assert data.startswith(b'\x89PNG')
    i=8;body=b''
    while i<len(data):
        length=struct.unpack_from('>I',data,i)[0]
        kind=data[i+4:i+8]
        p=data[i+8:i+8+length]
        if kind==b'IHDR':
            w,h,depth,ct,_,_,interlace=struct.unpack('>IIBBBBB',p)
            assert depth==8 and ct in (2,6) and not interlace
            pixels=3 if ct==2 else 4
        if kind==b'IDAT':body+=p
        i+=12+length
    rows=zlib.decompress(body);stride=w*pixels
    offset=int(w*x)*pixels
    prev=bytearray(stride)
    for i in range(int(h*y)+1):
        n=i*(stride+1)
        mode=rows[n]
        row=bytearray(rows[n+1:n+1+stride])
        if mode==2:
            for k in range(offset,offset+3):row[k]=(row[k]+prev[k])&255
        elif mode in [1,3,4]:
            # Other filters need the entire row prefix, including the previous one.
            return all_rows(rows,w,h,x,y,pixels)
        else:assert mode==0
        prev=row
    return list(prev[offset:offset+3])
def all_rows(data,w,h,x,y,pixels):
    stride=w*pixels
    end=int(w*x)*pixels
    prev=bytearray(stride)
    for i in range(int(h*y)+1):
        n=i*(stride+1);mode=data[n]
        row=bytearray(data[n+1:n+1+stride])
        if mode:
            for k in range(end+3):
                a=row[k-pixels] if k>=pixels else 0
                b=prev[k]
                c=prev[k-pixels] if k>=pixels else 0
                if mode==1:r=a
                elif mode==2:r=b
                elif mode==3:r=(a+b)//2
                else:
                    z=a+b-c
                    p,q,r0=abs(z-a),abs(z-b),abs(z-c)
                    r=a if p<=q and p<=r0 else b if q<=r0 else c
                row[k]=(row[k]+r)&255
        prev=row
    return list(prev[end:end+3])
def legacy_start(backend,folder,environment):
    source=Path('/test/legacy')
    index=source/'.tang-workspace/index.sqlite'
    original=sha(index)
    prefs=folder/'config/tang-video/native-preferences.json'
    prefs.parent.mkdir(parents=True)
    prefs.write_text(encode(dict(workspace=source,theme='light',category='我的片段',sub='',confirmAI=False)))
    with Browser(folder,environment=environment) as w:
        w.wait('document.querySelector(".welcome h2")?.textContent==="发现旧版工作区"')
        assert w.api('snapshot')['legacyFormat']==2
        assert w.js('return document.querySelector(".welcome .primary").innerText.trim()')=='导入旧版副本'
        w.quit_ui()
    env={**isolated(folder),**environment}
    data=json.loads(checked([BIN/'tang-video-cli','-w',source,'upgrade_copy',folder],env=env,timeout=60))
    assert data['ok']
    report=data['result']
    assert report['from']==2 and report['to']==4 and report['stats']['assets']==1 and report['stats']['films']==2
    with Browser(folder,report['path'],environment=environment) as w:
        w.wait('!!document.querySelector("[data-app=library]:enabled")')
        snap=w.api('snapshot')
        assert not snap.get('problem') and snap['lib']['id']==report['workspace']
        assert len(snap['lib']['assets'])==1 and json.loads(prefs.read_text())['workspace']==report['path']
        pid=w.api('video.info')['pid']
        w.quit_ui()
    until(lambda:not Path(f'/proc/{pid}/exe').exists(),timeout=14,delay=.2)
    assert sha(index)==original
    emit(guest=backend,legacyReadOnly=2,imported=4,assets=1,films=2)

def run():
    backend=os.environ['GDK_BACKEND']
    home=Path(os.environ['HOME'])
    root=home/'headless'
    with tempfile.TemporaryDirectory(prefix='tang-guest-',dir='/tmp') as d:
        folder=Path(d)
        environment={'XDG_DATA_HOME':str(home/'.local/share'),'TANG_IDLE_SECONDS':'4'}
        legacy_start(backend,folder/'upgrade',environment)
        with Browser(folder,root,environment=environment) as w:
            w.wait('!!document.querySelector("[data-app=library]:enabled")')
            snap=w.api('snapshot')
            assert len(snap['lib']['assets'])==2
            pid=w.api('video.info')['pid']
            w.js('document.querySelector("[data-app=library]").click()')
            w.wait('!!document.querySelector(".open-asset")')
            w.js('document.querySelector(".open-asset").click()')
            w.wait('document.querySelector(".source-frame img")?.naturalWidth>0')
            def check(index,source='img'):
                # Paused seeks display a PTS-decoded still. At EOF the still
                # has been released and the video surface keeps its last frame.
                x,y=w.js("""const box=document.querySelector('.source-frame '+arguments[0]).getBoundingClientRect()
                             return [(box.left+box.width/2)/innerWidth,(box.top+box.height/2)/innerHeight]""",source)
                png=folder/'screen.png'
                def color():
                    w.snap(png);return pixel(png,x,y)
                rgb=until(color,lambda rgb:rgb[index]>170 and all(v<70 for n,v in enumerate(rgb) if n!=index),timeout=10)
                return rgb
            red=check(0)
            w.js("""
                const slider=document.querySelector(".source-position")
                Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(slider,'4200')
                slider.dispatchEvent(new Event('input',{bubbles:true}))
                slider.dispatchEvent(new Event('change',{bubbles:true}))
            """)
            blue=check(2)
            w.js('document.querySelector("[title=播放原片]").click()')
            w.wait('document.querySelector(".source-frame video")?.currentTime>4.4')
            w.wait('document.querySelector(".source-frame video")?.ended')
            w.wait('!document.querySelector(".source-frame img")')
            last=check(2,'video')
            emit(guest=backend,desktop=snap['version'],screens=[red,blue,last],player='ended')
            w.quit_ui()
        until(lambda:not Path(f'/proc/{pid}/exe').exists(),timeout=14,delay=.2)
if __name__=='__main__':run()
