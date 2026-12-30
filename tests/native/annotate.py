"""Collect independent human retrieval labels and transcriptions.
The offline form never contains suggested answers or engine output.
"""
import argparse
from version_data import VERSION
import random
import shutil
import zipfile
from boards import BOARDS, HERE, ROOT, fixtures, sha, distance, normalize, emit, json, Path, tempfile, encode

DATA=ROOT/'docs/benchmarks'/VERSION/'boards.jsonl'


def dataset():
    records=[json.loads(s) for s in DATA.read_text().splitlines()]
    labels=records[0]
    assert labels['labels']==sha(HERE/'storyboards.json')
    assert len(BOARDS)==20 and len(labels['sha256'])==21
    names=[s[:20] for s in labels['sha256'][:-1]]
    assert len(set(names))==20
    return labels,names,records


def build(target):
    target.mkdir(parents=True,exist_ok=True)
    if list(target.iterdir()):
        raise SystemExit('请使用空目录，保留已有评审顺序。')
    labels,names,_=dataset()
    with tempfile.TemporaryDirectory(prefix='tang-labels-') as td:
        files=fixtures(Path(td))
        assert [sha(f) for f in files]==labels['sha256']
        for src,name in zip(files,names):
            shutil.copyfile(src,target/(name+'.mp4'))
    rng=random.SystemRandom()
    gallery=rng.sample(names,len(names))
    audio=rng.sample(names,len(names))
    order=rng.sample(list(range(len(names))),len(names))
    while any(audio[k]==names[n] for k,n in enumerate(order)):
        rng.shuffle(audio)
    questions=[dict(id=n+1,query=BOARDS[n][1],audio=audio[k]) for k,n in enumerate(order)]
    form=dict(dataset=sha(DATA),gallery=gallery,questions=questions)
    template=(HERE/'annotate.html').read_text()
    (target/'index.html').write_text(template.replace('/* DATA */null',encode(form)))
    for pkg in ['gnome-control-center-faces','ubuntu-wallpapers-resolute']:
        shutil.copyfile(Path('/usr/share/doc')/pkg/'copyright',target/(pkg+'.txt'))
    with zipfile.ZipFile(target.parent/'分镜标注.zip','w',compression=zipfile.ZIP_DEFLATED) as archive:
        for f in sorted(target.iterdir()):
            archive.write(f,'分镜标注/'+f.name)
    emit(videos=len(names),identicalToTestInputs=True,humanLabels=0)


def score(target,answers):
    labels,names,records=dataset()
    response=json.loads(answers.read_text())
    # Every regenerated form has a different audio/question assignment.
    # Match the delivered form as well as the underlying set of clips.
    head,tail=(HERE/'annotate.html').read_text().split('/* DATA */null')
    page=(target/'index.html').read_text()
    assert page.startswith(head) and page.endswith(tail)
    form=json.loads(page[len(head):-len(tail)])
    assert response['dataset']==form['dataset']==sha(DATA)
    assert sorted(form['gallery'])==sorted(names)
    items=response['items']
    assert set(items)==set(map(str,range(1,len(names)+1)))
    assert {v['audio'] for v in items.values()}==set(names)
    assert sorted(row['id'] for row in form['questions'])==list(range(1,len(names)+1))
    for row in form['questions']:
        assert row['query']==BOARDS[row['id']-1][1]
        assert row['audio']==items[str(row['id'])]['audio'],'本次标注与所选题目顺序不匹配'
    assert all(sha(target/(n+'.mp4'))==h for n,h in zip(names,labels['sha256']))
    choices={}
    spoken={}
    for i,v in items.items():
        assert v['clip'] in names+['none']
        choices[int(i)]=names.index(v['clip'])+1 if v['clip']!='none' else None
        assert isinstance(v['transcript'],str) and len(v['transcript'])<=100
        assert type(v['unclear']) is bool
        text=normalize(v['transcript'])
        assert bool(text)!=v['unclear']
        spoken[names.index(v['audio'])+1]=text
    for engine in ['0.10.0',VERSION]:
        qs=[x for x in records if x.get('engine')==engine and 'group' in x]
        assert len(qs)==len(names)
        top1=top5=errors=chars=0
        for q in qs:
            i=q['group']
            expected=choices[i]
            top1+=int(expected in q['top'][:1])
            top5+=int(expected in q['top'])
            if spoken[i]:
                errors+=distance(spoken[i],normalize(q['recognized']))
                chars+=len(spoken[i])
        emit(engine=engine,top1=top1,top5=top5,total=len(choices),
             noApplicableImage=[k for k,v in choices.items() if v is None],
             unclearAudio=[k for k,v in spoken.items() if not v],
             chars=chars,errors=errors,cer=round(errors/chars,5) if chars else None)


if __name__=='__main__':
    if not __debug__:raise SystemExit('需要启用断言')
    parser=argparse.ArgumentParser()
    parser.add_argument('directory',type=Path)
    parser.add_argument('--score',type=Path)
    args=parser.parse_args()
    if args.score:score(args.directory,args.score)
    else:build(args.directory)
