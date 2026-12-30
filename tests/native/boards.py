"""Twenty fixed, independently described images with unrelated spoken
sentences. Compare the engines on the SAME files, before any reporting.
Synthetic pronunciation stress test, not a measure of population-level CER.
"""
from patterns import *
from version_data import VERSION
import ctypes as ct
import unicodedata,wave
HERE=Path(__file__).parent
BOARDS=json.loads((HERE/'storyboards.json').read_text())
def synth():
    lib=ct.CDLL('libespeak-ng.so.1')
    rate=lib.espeak_Initialize(2,0,None,0)
    assert rate>0 and lib.espeak_SetVoiceByName(b'cmn')==0
    buf=[]
    @ct.CFUNCTYPE(ct.c_int,ct.c_void_p,ct.c_int,ct.c_void_p)
    def cb(p,n,e):
        if p:buf.append(ct.string_at(p,2*n))
        return 0
    lib.espeak_SetSynthCallback(cb)
    def say(text,file):
        assert cb
        buf.clear()
        raw=text.encode()
        assert lib.espeak_Synth(raw,len(raw)+1,0,1,0,0x1001,None,None)==0
        with wave.open(str(file),'wb') as w:
            w.setparams((1,2,rate,0,'NONE','not compressed'))
            w.writeframes(b''.join(buf))
    return say
def fixtures(home):
    files=[]
    say=synth()
    for n,(name,query,text) in enumerate(BOARDS):
        src=Path('/usr/share/pixmaps/faces' if n<15 else '/usr/share/backgrounds')/(name+'.jpg')
        wav=home/'spoken.wav'
        say(text,wav)
        # Anonymous filenames do not reveal the answer. No test metadata is
        # placed in titles, labels, notes or media container tags.
        path=home/('asset-'+str(n).zfill(2)+'.mp4')
        ff('-i',src,'-i',wav,'-map_metadata','-1','-vf','scale=512:512:force_original_aspect_ratio=decrease:force_divisible_by=2,tpad=stop_mode=clone:stop_duration=6',
           '-c:v','libx264','-pix_fmt','yuv420p','-threads','2','-c:a','aac','-shortest',path)
        files.append(path)
    files.append(ROOT/'.build/intelligence/zh.wav')
    return files
def normalize(text):
    return ''.join(c for c in unicodedata.normalize('NFKC',text).casefold() if c.isalnum())
def distance(a,b):
    row=list(range(len(b)+1))
    for i,x in enumerate(a,1):
        prior=row
        row=[i]
        for j,y in enumerate(b,1):
            row.append(min(prior[j]+1,row[-1]+1,prior[j-1]+(x!=y)))
    return row[-1]
def metrics(tag,r):
    ranking=r['ranking']
    assert len(ranking)==len(BOARDS)==20 and len(r['subtitles'])==21
    words=[normalize(''.join(c['text'] for c in line)) for line in r['subtitles']]
    total=errors=0
    for n,(_,query,text) in enumerate(BOARDS):
        expected=normalize(text)
        err=distance(expected,words[n])
        total+=len(expected);errors+=err
        emit(engine=tag,group=n+1,query=query,top=[j+1 for j in ranking[n]],reference=text,recognized=words[n],errors=err)
    example='开放时间早上9点至下午5点'
    result=dict(top1=sum(bool(row and row[0]==n) for n,row in enumerate(ranking)),top5=sum(n in row for n,row in enumerate(ranking)),groups=20,
                chars=total,errors=errors,cer=round(errors/total,5),sample=words[-1],sampleErrors=distance(example,words[-1]))
    emit(engine=tag,**result)
    return result
def native(s,files):
    ids=[a['id'] for a in load(s,files)]
    jobs=s('analyze_assets',dict(ids=ids,vision=True,voice=True),True)
    assert all(j['state']=='done' for j in jobs)
    ranking=[]
    for _,query,_ in BOARDS:
        hits=s('semantic_search',dict(query=query,options=dict(max=5,ids=ids[:20])))
        ranking.append([ids.index(hit['asset']) for hit in hits])
    captions=[s('studio.insight',dict(id=k))['subtitles'] for k in ids]
    for rows in captions:
        assert all(cue['start']>=0 and cue['end']>cue['start'] for cue in rows)
    return dict(ranking=ranking,subtitles=captions)
def run():
    with tempfile.TemporaryDirectory(prefix='tang-board-') as d:
        home=Path(d)
        files=fixtures(home)
        emit(sha256=[sha(file) for file in files],labels=sha(HERE/'storyboards.json'))
        with Service(home/'current') as s:
            enable_models(s)
            result=metrics(VERSION,native(s,files))
        expected,=[r for r in (json.loads(row) for row in
                   (ROOT/'docs/benchmarks/1.3.0/boards.jsonl').read_text().splitlines())
                   if r.get('engine')=='1.3.0' and 'top1' in r]
        assert result['top5']>=expected['top5'] and result['errors']<=expected['errors']
        assert result['sampleErrors']<=expected['sampleErrors']
if __name__=='__main__':run()
