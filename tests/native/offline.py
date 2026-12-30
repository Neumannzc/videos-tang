"""Real Chinese CLIP, SenseVoice, title, transition, audio, and CPU export."""
from harness import *
def speech(folder):
    src=folder/'带语音的原片.mp4'
    args=[]
    for color in ['red','blue','black','red']:
        args+=['-f','lavfi','-i',f'color=c={color}:s=320x180:r=25:d=1.5']
    ff(*args,'-i',ROOT/'.build/intelligence/zh.wav','-filter_complex','[0:v][1:v][2:v][3:v]concat=n=4:v=1:a=0[v]',
       '-map','[v]','-map','4:a','-c:v','libx264','-threads','2','-c:a','aac','-t','6',src)
    return src
def run():
    with tempfile.TemporaryDirectory(prefix='tang-offline-',dir='/tmp') as d:
        folder=Path(d);env=isolated(folder)
        env.update(PATH='/usr/bin:/bin',TANG_IDLE_SECONDS='4',LANG='C.UTF-8')
        env.pop('LD_LIBRARY_PATH',None)
        cmd=[BIN/'tang-video-cli','-w',folder/'work']
        def call(method,**params):
            out=subprocess.run([*cmd,*(['--init'] if method=='import_assets' else []),method,encode(params)],
                    stdout=subprocess.PIPE,cwd=folder,env=env,timeout=210)
            resp=json.loads(out.stdout)
            assert out.returncode==0 and resp['ok'],str(resp.get('error'))+' '+encode(resp.get('result'))[:1600]
            return resp['result']
        k=call('import_assets',files=[speech(folder)])[0]['asset']
        enable_models(lambda method,params:call(method,**params))
        spec=dict(name='离线制作',ids=[k],queries=['蓝色','红色'],count=2,seconds=3,ratio='9:16',title='测试标题',
                  vision=True,captions=True,fade=True,delivery='review',resolution=540,device='cpu')
        try:
            then=time.perf_counter()
            p=call('create_video',**spec)
            ms=round((time.perf_counter()-then)*1000)
            assert p['state']=='review' and p['duration']==3000 and p['sources'][0]['analysis']['attempts']==1
            labels=[d['chosen']['label'] for d in p['decisions']]
            assert labels==['纯蓝色','纯红色'],labels
            film=call('open_film',id=p['film'])
            videos=[i for i in film['items'] if i['kind']=='video']
            words=[i for i in film['items'] if i['kind']=='text' and i['text']!=spec['title']]
            assert any(i.get('text')==spec['title'] for i in film['items'])
            assert words and all(i['text'] and 0<=i['start']<i['start']+i['length']<=3000 for i in words)
            assert len({i['text'] for i in words})==len(words),words
            assert videos[1]['intro']=='dissolve'
            done=call('control_video',id=p['id'],action='approve',revision=p['revision'])
            assert done['state']=='done'
            m=json.loads(Path(done['manifestPath']).read_text())
            assert m['sha256']==sha(done['outputPath'])
            assert [c['sourceInMs'] for c in m['clips']]==[i['offset'] for i in videos]
            assert [c['source']['asset'] for c in m['clips']]==[k,k]
            assert m['media']['audio']
            assert [m['media'][key] for key in ['width','height','duration']]==[540,960,3000]
            assert int(frames(done['outputPath'])[0]['nb_read_frames'])==90
            reused=call('create_video',**spec)
            assert reused['state']=='review' and reused['sources'][0]['analysis']['reused']
            emit(version=m['version'],reviewMs=ms,labels=labels,captions=[i['text'] for i in words],title=True,fade=True,
                 engine=m['engine'],encoder=m['encoder'],duration=m['media']['duration'],audio=True,reused=True,checksum=True)
        finally:
            call("shutdown",interrupt=True)
if __name__=='__main__':run()
