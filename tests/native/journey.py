"""Make a portable, re-editable acceptance example with real local inference.

A scripted Chat Completions response can request a shot list. It does not get
the filenames, answer IDs or the ASR reference text. The editor test uses the
known speech script only AFTER freezing the first choices and subtitles.
"""
import argparse
from array import array
from collections import defaultdict
import copy
import json
from math import sqrt
from pathlib import Path
import re
import shutil
import tempfile
from uuid import uuid4
import wave
from zipfile import ZipFile, ZIP_DEFLATED
from boards import BOARDS, distance, normalize, synth
from blind import material
from harness import enable_models, BIN, Service, Model, emit, ff, frames, sha, until
from production_bench import Sample
from version_data import VERSION

ORDER=[12,1,19,6,10,5,15,16,11,17]
REQUESTS=[BOARDS[i-1][1] for i in ORDER]
BRIEF=('请用最近 20 条本地素材做一条 30 秒方形短片，从中选 10 个镜头。'
       '按这个顺序选画面，'+'、'.join(REQUESTS)+'。保留原声，加字幕，不联网补采，先审片。')
PROJECT='沿途.tangproject'
ARCHIVE='沿途 · 可编辑工程.zip'


def footage(folder):
    source=material(folder)
    speak=synth()
    outputs=[]
    for i,item in enumerate(source):
        speech=folder/'speech.wav'
        speak(BOARDS[i][2],speech)
        with wave.open(str(speech)) as f:
            seconds=f.getnframes()/f.getframerate()
        # Keep each complete utterance inside the eventual three-second interval.
        speed=max(1,seconds/2.52)
        movie=folder/f'source-{i:02}.mp4'
        # Timestamp the actual padded samples. An AAC packet with a long
        # duration alone would leave a gap when decoding the source as PCM.
        ff('-i',item,'-i',speech,'-map','0:v','-map','1:a','-map_metadata','-1',
           '-c:v','copy','-af',f'atempo={speed:.6f},adelay=300:all=1,apad,asetpts=N/SR/TB',
           '-c:a','aac','-ar','48000','-t','3.2','-movflags','+faststart',movie)
        track=array('h',ff('-i',movie,'-vn','-ac','1','-ar','8000','-f','s16le','-'))
        assert len(track)==25600 and max(map(abs,track))>130
        assert max(map(abs,track[:1600]))<130 and max(map(abs,track[-1600:]))<130
        outputs.append(movie)
    return outputs


def stamp(t):
    t=round(t)
    return f'00:00:{t//1000:02},{t%1000:03}'


def subtitles(lines,file):
    body=[f"{k+1}\n{stamp(v['start'])} --> {stamp(v['start']+v['length'])}\n{v['text']}\n"
          for k,v in enumerate(sorted(lines,key=lambda v:v['start']))]
    file.write_text('\n'.join(body),encoding='utf-8')


def edit(film,picks,out):
    text=[i for i in film['items'] if i['kind']=='text']
    clips=sorted([i for i in film['items'] if i['kind']=='video'],key=lambda i:i['start'])
    assert len(clips)==10 and text
    subtitles(text,out/'初版自动识别.srt')
    raw=defaultdict(str)
    for cue in sorted(text,key=lambda c:c['start']):
        raw[int((cue['start']+cue['length']/2)//3000)]+=cue['text']
    report=[]
    updated=[]
    for i,(v,source) in enumerate(zip(clips,picks)):
        assert v['start']==i*3000 and v['length']==3000
        script=BOARDS[source-1][2]
        ref=normalize(script)
        report.append(dict(slot=i+1,query=REQUESTS[i],expected=ORDER[i],selected=source,startMs=i*3000,
            automatic=raw[i],script=script,chars=len(ref),errors=distance(ref,normalize(raw[i]))))
        cue=copy.deepcopy(text[0])
        cue.update(id=uuid4().hex,text=script,start=i*3000+130,length=2650)
        updated.append(cue)
    subtitles(updated,out/'按原稿校订.srt')
    film['items']=[v for v in film['items'] if v['kind']!='text']+updated
    return report


def export(s,model,sources,folder,out):
    s('models',model.profile())
    meter=Sample(s)
    times={}
    try:
        meter.begin('import')
        ids=[v['asset'] for v in s('import_assets',dict(files=sources),True)]
        assert len(set(ids))==20
        times['importMs']=meter.elapsed()
        model.call('create_video',name='沿途',count=10,seconds=30,ratio='1:1',queries=REQUESTS,
                   vision=True,localLimit=20,captions=True,silent=False,delivery='review')
        approval=s.turn(BRIEF)
        assert approval.get('approval'),approval['messages'][-2:]
        assert not s('list_productions')
        meter.begin('review')
        s('agent.approve',dict(token=approval['approval']['token'],allow=True))
        agent=until(lambda:s('agent.state'),lambda state:not state['busy'])
        ident=next(m['production'] for m in reversed(agent['messages']) if m.get('production'))
        first=s.production(ident,timeout=360)
        times['reviewMs']=meter.elapsed()
        picks=[ids.index(d['chosen']['asset'])+1 for d in first['decisions']]
        emit(step='selected',picks=picks,duration=first['duration'],**times)
        assert first['revision']==1 and first['duration']==30000 and len(first['sources'])==20
        assert all(first['spec'][k] for k in ['vision','captions']) and not first['spec']['silent']
        assert not first.get('output') and first['spec']['maxDownloads']==0
        assert all(v['analysis']['attempts']==1 for v in first['sources'])
        assert len(picks)==len(set(picks))==10
        film=s('open_film',dict(id=first['film']))
        rows=edit(film,picks,out)
        meter.begin('refresh')
        s('studio.save',dict(film=film))
        s('control_video',dict(id=ident,action='approve',revision=1),fail=True)
        new=s('control_video',dict(id=ident,revision=2,action='refresh'),True)
        assert new['state']=='review' and new['revision']==2
        assert new['preview']['hash']!=first['preview']['hash']
        times['refreshMs']=meter.elapsed()
        model.call('control_video',action='approve',revision=2)
        meter.begin('delivery')
        d=s.turn('确认导出当前版本',approve=True)
        assert d['messages'][-2]['role']=='tool',d['messages'][-2:]
        done=s.production(ident,'done',timeout=300)
        times['deliveryMs']=meter.elapsed()
        assert done['approved']==done['revision']==2 and len(s('list_productions'))==1
    finally:
        meter.join()
    receipt=Path(done['manifestPath'])
    delivery=json.loads(receipt.read_text())
    assert [v['source']['sha256'] for v in delivery['clips']]==[sha(sources[i-1]) for i in picks]
    for path in (Path(done['outputPath']),receipt):
        shutil.copyfile(path,out/path.name)
    bundle=Path(s('studio.pack',dict(id=film['id'],folder=folder),True)['path'])
    shutil.copytree(bundle,out/PROJECT)
    return dict(version=VERSION,engineHash=sha(BIN/'tangd'),brief=BRIEF,scriptedModel=True,models=['vision','voice'],
                candidates=len(sources),slots=rows,shotHits=sum(v['expected']==v['selected'] for v in rows),
                errors=sum(v['errors'] for v in rows),chars=sum(v['chars'] for v in rows),
                inputs=[sha(f) for f in sources],priorWrites=0,staleApprovalBlocked=True,timing=times,
                peakPssMiB=meter.mx,revision=2,encoder=delivery['encoder'],renderer=delivery['engine'],
                video=delivery['file'],sheet=receipt.name)


def audio(src,offset,length):
    data=ff('-ss',f'{offset/1000:.4f}','-i',src,'-t',str(length),'-ac','1','-ar','8000',
            '-vn','-f','s16le','-')
    samples=array('h',data)
    assert len(samples)>=length*8000-80
    # RMS in 10 ms blocks. Allow for one AAC block of rounding in the decoder.
    return [sqrt(sum(x*x for x in samples[i:i+80])/80) for i in range(0,length*8000,80)]


def similarity(a,b):
    def normalized(x,y):
        denom=sqrt(sum(s*s for s in x)*sum(t*t for t in y))
        return sum(s*t for s,t in zip(x,y))/max(denom,1)
    return max(normalized(a[3:-3],b[3+i:len(b)-3+i]) for i in range(-2,3))


def thumbnail(path,ms):
    # Center portion excludes the burned-in lower third.
    frame=ff('-ss',str(ms/1000),'-i',path,'-frames:v','1','-vf',
             'crop=iw*0.8:ih*0.5:iw*0.1:ih*0.17,scale=32:20:flags=area,format=gray',
             '-f','rawvideo','-')
    assert len(frame)==640
    return frame


def read(path):
    text=path.read_text()
    assert not re.search(r'/(home|tmp)/|https?://',text)
    return json.loads(text)


def confirm(root,report):
    pack=root/PROJECT
    info=read(pack/'film.json')
    meta=read(root/report['sheet'])
    video=root/report['video']
    assert meta['version']==report['version']==VERSION and meta['revision']==report['revision']==2
    assert sha(video)==meta['sha256'] and video.name==meta['file']
    v,a=frames(video)
    assert int(v['nb_read_frames'])==900 and float(v['duration'])==30 and abs(float(a['duration'])-30)<=1/30
    assert v['width']==v['height'] and v['avg_frame_rate']=='30/1'
    assert len(info['files'])==len(meta['clips'])==len(report['slots'])==10
    sources={}
    for f in info['files']:
        path=pack/f['file']
        assert path.resolve().is_relative_to(pack.resolve()) and sha(path)==f['sha']
        sources[f['sha']]=path
    assert set(sources)=={clip['source']['sha256'] for clip in meta['clips']}
    captions=sorted([v for v in info['film']['items'] if v['kind']=='text'],key=lambda v:v['start'])
    assert [v['text'] for v in captions]==[r['script'] for r in report['slots']]
    assert report['candidates']==len(set(report['inputs']))==20
    assert [r['expected'] for r in report['slots']]==ORDER
    assert [r['query'] for r in report['slots']]==REQUESTS
    assert report['shotHits']==sum(r['selected']==r['expected'] for r in report['slots'])
    assert report['errors']==sum(distance(normalize(r['script']),normalize(r['automatic'])) for r in report['slots'])
    assert report['chars']==sum(len(normalize(r['script'])) for r in report['slots'])
    clips=meta['clips']
    rgb=[]
    sound=[]
    for i,(entry,r) in enumerate(zip(clips,report['slots'])):
        identity=entry['source']['sha256']
        assert report['inputs'][r['selected']-1]==identity
        assert r['script']==BOARDS[r['selected']-1][2]
        assert entry['visible'] and entry['durationMs']==3000 and entry['startMs']==i*3000
        assert entry['firstVisibleFrame']==i*90
        rgb.append(thumbnail(sources[identity],entry['sourceInMs']+1500))
        sound.append(audio(sources[identity],entry['sourceInMs'],3))
    track=audio(video,0,30)
    results=[]
    for i in range(10):
        shot=thumbnail(video,3000*i+1500)
        distances=[sum(abs(x-y) for x,y in zip(shot,source))/len(shot) for source in rgb]
        sim=[similarity(track[i*300:(i+1)*300],src) for src in sound]
        assert distances.index(min(distances))==sim.index(max(sim))==i,(i,distances,sim)
        assert distances[i]<8 and sim[i]>.80,(i,distances[i],sim[i])
        results.append(dict(slot=i+1,mae=round(distances[i],3),envelope=round(sim[i],4)))
    return dict(verified=results,frames=900,seconds=30,width=v['width'],height=v['height'],sha256=meta['sha256'])


def run(target):
    assert not target.exists(),'请选择新目录以保留之前的版本'
    target.parent.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='tang-journey-',dir='/tmp') as tmp:
        home=Path(tmp)
        out=home/'沿途'
        out.mkdir()
        files=footage(home)
        with Service(home/'first') as s, Model() as m:
            enable_models(s)
            report=export(s,m,files,home,out)
        report.update(confirm(out,report))
        emit(step='checked',**report)
        with Service(home/'clean') as t:
            ref=t('studio.unpack',dict(folder=out/PROJECT),True)
            current=t('open_film',dict(id=ref['film']))
            assert len(t('library_search'))==10
            exported=t('export_film',dict(id=current['id'],revision=current['revision'],
                        settings=dict(device='cpu',width=report['width'],height=report['height'],name='独立复查')),True)
            assert exported['state']=='done',exported
            target_file=exported['path']
            v,a=frames(target_file)
            assert int(v['nb_read_frames'])==900 and abs(float(a['duration'])-30)<=1/30
            assert v['width']==report['width'] and v['height']==report['height']
            # Check the independent CPU export against the original delivery.
            raw=ff('-i',out/report['video'],'-i',target_file,'-filter_complex',
                   '[0:v][1:v]ssim=stats_file=-','-an','-f','null','-')
            vals=[float(v) for v in re.findall(rb'All:([0-9.]+)',raw)]
            assert len(vals)==900 and min(vals)>.95,min(vals) if vals else None
            first=audio(out/report['video'],0,30)
            second=audio(target_file,0,30)
            levels=[similarity(first[k:k+300],second[k:k+300]) for k in range(0,3000,300)]
            assert min(levels)>.95,levels
            report['reopen']=dict(files=10,frames=len(vals),cpu=True,ssim=round(sum(vals)/len(vals),6),
                                   minimum=min(vals),sha256=sha(target_file),
                                   audioEnvelope=[round(v,6) for v in levels])
        for pkg in ['gnome-control-center-faces','ubuntu-wallpapers-resolute']:
            shutil.copyfile(Path('/usr/share/doc')/pkg/'copyright',out/(pkg+'.txt'))
        (out/'打开示例.txt').write_text(
            f'棠剪 {VERSION}　/　沿途\n\n在专业剪辑的工程列表选择「导入工程包」，选择同目录的「沿途.tangproject」文件夹，'
            '其中有工程数据和 10 条引用的素材。建议在空白测试工作区体验。可修改字幕、替换片段和重新导出。'
            '便携工程不包含原任务的批准记录。\n\n本工程为第二版。初版字幕由本机模型生成。'
            '第二版用合成语音的已知原稿校订，两个版本的字幕另存为 SRT。\n\n画面来自本机 Ubuntu 系统样图，'
            '使用轻微推近，配有 eSpeak NG 合成语音。来源与许可参阅两份附带的说明。'
            '对话使用脚本回复。画面检索、语音识别、选片、导出和重新导入使用本机实际程序。\n')
        report['files']={p.relative_to(out).as_posix():sha(p) for p in out.rglob('*') if p.is_file()}
        with ZipFile(home/ARCHIVE,'w',compression=ZIP_DEFLATED) as z:
            for p in sorted(out.rglob('*')):
                if p.is_file() and p.name not in (report['video'],report['sheet']):
                    z.write(p,'沿途/'+p.relative_to(out).as_posix())
        report['archive']=sha(home/ARCHIVE)
        target.mkdir()
        shutil.copytree(out,target/'journey')
        shutil.copyfile(home/ARCHIVE,target/ARCHIVE)
        (target/'journey.json').write_text(json.dumps(report,indent=2,ensure_ascii=False)+'\n')
        emit(step='portable',**report['reopen'])


if __name__=='__main__':
    if not __debug__:raise SystemExit('请启用断言')
    p=argparse.ArgumentParser()
    p.add_argument('target',type=Path)
    run(p.parse_args().target.resolve())
