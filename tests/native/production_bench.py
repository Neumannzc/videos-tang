"""Measure memory and latency during native production."""
from harness import *


def pss(pid):
    total = 0
    stack = [pid]
    seen = set()
    while stack:
        child = stack.pop()
        if child in seen:
            continue
        seen.add(child)
        proc = Path('/proc')/str(child)
        for file in (proc/'task').glob('*/children'):
            try:
                stack.extend(map(int,file.read_text().split()))
            except (FileNotFoundError,ProcessLookupError):
                pass
        try:
            lines = (proc/'smaps_rollup').read_text().splitlines()
            total += int(next(v.split()[1] for v in lines if v.startswith('Pss:')))
        except (FileNotFoundError,ProcessLookupError,StopIteration):
            pass
    return round(total/1024,1)


class Sample:
    def __init__(self,daemon):
        self.daemon=daemon
        self.step='prepare'
        self.mx={}
        self.stop=threading.Event()
        self.thread=threading.Thread(target=self.sample,daemon=True)
        self.thread.start()
    def sample(self):
        while not self.stop.is_set():
            step=self.step
            value=pss(self.daemon.process.pid)
            self.mx[step]=max(self.mx.get(step,0),value)
            self.stop.wait(.04)
    def begin(self,key):
        self.step=key
        self.start=time.perf_counter()
    def elapsed(self):return round((time.perf_counter()-self.start)*1000)
    def join(self):
        self.stop.set()
        self.thread.join()
def run():
    with Model() as model, Service() as s:
        meter=Sample(s)
        try:
            files=[]
            for n,color in enumerate(['ff3131','3155ff','3add4e','f9d23d','884ca3','49cbde','fd8f43','254750','cfd6e8','af395b']):
                name=s.folder/f'镜头 {n+1}.mp4'
                ff('-f','lavfi','-i',f'color=c=0x{color}:s=720x1280:r=25','-f','lavfi','-i','testsrc2=size=480x320:rate=25',
                   '-f','lavfi','-i',f'sine=frequency={220+30*n}:sample_rate=48000','-filter_complex','[0:v][1:v]overlay=120:470',
                   '-t','3.8','-threads','2','-c:v','libx264','-preset','veryfast','-pix_fmt','yuv420p','-c:a','aac',name)
                files.append(name)
            s('models',model.profile())
            meter.begin('import')
            jobs=s('import_assets',{'files':files},True)
            assert len({j['asset'] for j in jobs})==10,jobs
            emit(step='import',ms=meter.elapsed())
            def request(text):
                d=s.turn(text,True)
                return next(m['production'] for m in reversed(d["messages"]) if m.get('tool'))
            model.call('create_video',name='彩色时刻',count=10,seconds=30,ratio='9:16',localLimit=10,delivery='review')
            meter.begin('review')
            ident=request('用最近 10 条本地素材制作一条 30 秒竖屏短片，每条一个镜头，保留原声，先审片。')
            first=s.production(ident)
            review=meter.elapsed()
            assert len({v['chosen']['asset'] for v in first['decisions']})==10
            assert first['duration']==30000 and first['preview']['media']['audio']
            assert len(s('open_film',{'id':first['film']})['items'])==10
            emit(step="review",ms=review,stats=first['preview']['stats'])
            model.call('control_video',action='approve')
            meter.begin('export')
            assert request('确认交付，导出这版成片')==ident
            result=s.production(ident,'done')
            export=meter.elapsed()
            meter.begin('verify')
            output=result["output"]
            info=output["media"]
            assert (info["width"],info["height"],info["duration"],info["audio"])==(1080,1920,30000,True),info
            sheet=json.loads(Path(result["manifestPath"]).read_text())
            assert sheet['sha256']==sha(result['outputPath'])==output['hash']
            assert [v['source']['asset'] for v in sheet['clips']]==[v['chosen']['asset'] for v in first['decisions']]
            video,audio=frames(result['outputPath'])
            assert int(video['nb_read_frames'])==900 and abs(float(video['duration'])-float(audio['duration']))<=.034
            emit(step="verified",reviewMs=review,exportMs=export,encoder=output['encoder'],engine=output['engine'],stats=output['stats'],
                 bytes=output['bytes'],v=video,a=audio,modelCalls=len(model.records),sources=len(sheet['clips']))
            meter.begin('warm')
            second=s("create_video",first['spec'],True)
            warm=meter.elapsed()
            reused=sum(bool(v['analysis'].get('reused')) for v in second['sources'])
            assert second["state"]=="review" and reused==10,second["sources"]
            emit(step="repeat",warmMs=warm,reused=reused)
            head,tail=second['decisions'][0],second['decisions'][-1]
            base=dict(id=second['id'],revision=second['revision'])
            s('edit_video',dict(**base,action='lock',clip=head['clip']))
            prev=s('open_film',{'id':second['film']})
            meter.begin("edit")
            offset=tail['offset']+240 if tail['offset']==tail['chosen']['start'] else tail['chosen']['start']
            revised=s("edit_video",dict(**base,action='replace',clip=tail['clip'],shot=tail['chosen']['id'],offset=offset),True)
            edit=meter.elapsed()
            assert revised['state']=='review' and revised['revision']==second['revision']+1
            assert revised['decisions'][0]['locked'] and revised['preview']['hash']!=second['preview']['hash']
            new=s('open_film',{'id':revised['film']})
            assert new['items'][:-1]==prev['items'][:-1] and new['items'][-1]['offset']==offset
            assert revised['preview']['stats']['hits']==9,revised['preview']['stats']
            assert int(frames(revised['previewPath'])[0]['nb_read_frames'])==900
            emit(step='edit',editMs=edit,stats=revised['preview']['stats'])
        finally:
            meter.join()
            emit(step='pssMiB',maxima=meter.mx)
if __name__=='__main__':
    run()
