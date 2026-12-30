"""Score the five anonymous pairs supplied with the current release. Scores may only be supplied by viewers."""
from boards import *
from version_data import VERSION
import argparse
import statistics

GROUPS=[
    ('通勤与阅读',[1,5,2,9]),
    ('桌边日常',[3,7,8,14]),
    ('走近自然',[6,10,4,15]),
    ('从天空到海岸',[12,11,13,19]),
    ('色彩变化',[16,17,20,18]),
]


def material(d):
    files=[]
    for n,(name,_,_) in enumerate(BOARDS):
        src=Path('/usr/share/pixmaps/faces' if n<15 else '/usr/share/backgrounds')/(name+'.jpg')
        path=d/f'item-{n:02d}.mp4'
        ff('-i',src,'-an','-map_metadata','-1','-vf',
           "scale=840:840:force_original_aspect_ratio=decrease,pad=840:840:(ow-iw)/2:(oh-ih)/2,zoompan=z='1+on*0.0008':x='iw/2-iw/zoom/2':y='ih/2-ih/zoom/2':d=80:s=540x540:fps=25,format=yuv420p",
           '-c:v','libx264','-crf','14','-threads','2',path)
        files.append(path)
    return files


def score(dest,answer):
    ratings=json.loads(answer.read_text())
    run=ratings['run']
    assert type(run) is str and len(run)==20 and all(c in '0123456789abcdef' for c in run)
    key=ROOT/'docs/benchmarks'/VERSION/'reviewer-key'/(run+'.json')
    order=json.loads(key.read_text())
    assert order['run']==run and len(order['groups'])==len(GROUPS)
    assert set(ratings['items'])=={f'{n}{side}' for n in range(1,6) for side in 'AB'}
    values={version:dict(fit=[],pace=[]) for version in ['0.10.0',VERSION]}
    for n,g in enumerate(order['groups'],1):
        assert set(g)=={'A','B'} and {v['engine'] for v in g.values()}==set(values)
        for side,row in g.items():
            key=str(n)+side
            assert sha(dest/(key+'.mp4'))==row['sha256']
            assert set(ratings['items'][key])=={'fit','pace'}
            for name in ('fit','pace'):
                nscore=ratings['items'][key][name]
                assert type(nscore) is int and 1<=nscore<=5
                values[row['engine']][name].append(nscore)
    for engine,items in values.items():
        emit(engine=engine,means={k:statistics.mean(v) for k,v in items.items()},scores=items)


if __name__=='__main__':
    if not __debug__:
        raise SystemExit('生成和复核匿名审片时请开启 Python 断言。')
    parser=argparse.ArgumentParser()
    parser.add_argument('directory',type=Path)
    parser.add_argument('--score',type=Path,required=True)
    args=parser.parse_args()
    score(args.directory,args.score)
