"""Separate a request for 12 metadata rows from a full semantic search.

Use one hard-linked valid clip for all rows to keep the material small.
No decoding, import or hash verification is part of these timings.
"""
import argparse
import os
from pathlib import Path
import sqlite3
import time

import harness
from harness import Service,emit,encode,fixture,sha

TOTAL=20_000
PROJECT='a5'*16
LABELS=('recent','project','filtered','selection','absent')


def identity(i):
    return f'{i:032x}'


def seed(s,n):
    file=fixture(s.folder,0,160,96,1)
    base=dict(kind='raw',sha=sha(file),width=160,height=96,duration=1000,
              audio=True,site='本机',topic='城市',size=file.stat().st_size,
              stamp=file.stat().st_mtime_ns/1e6,description='画面介绍和试剪标记'*26)
    with sqlite3.connect(s.root/'.tang-workspace/index.sqlite') as db:
        db.execute("insert into projects values(?,?)",(PROJECT,'短片'))
        for i in range(1,n+1):
            key=identity(i)
            rel=f'videos-materials/{i}.mp4'
            os.link(file,s.root/rel)
            title=('Street 街景' if i%17==0 else '室内')+str(i)
            row=dict(base,id=key,file=rel,title=title,created=i//5)
            db.execute('insert into assets values(?,?,NULL,?,?,0,?)',(key,rel,row['sha'],row['created'],encode(row)))
            if i%2==0:db.execute('insert into uses values(?,?)',(PROJECT,key))
        db.commit()
        db.execute('pragma wal_checkpoint(truncate)')
    db.close()


def scenarios(n):
    def descending(step):
        return range(n//step*step,0,-step)
    return [
        ({},descending(1)[:12]),
        (dict(project=PROJECT,offset=3),descending(2)[3:15]),
        (dict(project=PROJECT,keyword='sTrEeT 街',kind='raw',offset=2),descending(34)[2:14]),
        (dict(project=PROJECT,ids=list(map(identity,[6,9,10,3,2]))),[10,6,2]),
        (dict(keyword='未在目录中出现的词'),[]),
    ]


def memory(pid):
    def field(name,key):
        return int(next(v.split()[1] for v in Path(f'/proc/{pid}/{name}').read_text().splitlines()
                        if v.startswith(key+':')))
    return dict(pssKiB=field('smaps_rollup','Pss'),highRssKiB=field('status','VmHWM'))


def execute(s,n,measure=True):
    checks=[]
    for key,(params,expected) in zip(LABELS,scenarios(n)):
        laps=[]
        for _ in range(3 if measure else 1):
            start=time.monotonic_ns()
            items=s('library_search',dict(params,limit=12))
            laps.append(round((time.monotonic_ns()-start)/1e6,3))
            assert [x['id'] for x in items]==list(map(identity,expected)),(key,items[:1])
        checks.append(dict(query=key,ms=laps,results=len(expected),after=memory(s.process.pid)))
    return checks


def run(binary,edition,number):
    harness.BIN=binary
    harness.RES=binary/'resources'
    with Service() as s:
        seed(s,TOTAL)
        before=memory(s.process.pid)
        results=execute(s,TOTAL)
        emit(edition=edition,number=number,binary=sha(binary/'tangd'),rows=TOTAL,before=before,queries=results)


if __name__=='__main__':
    if not __debug__:raise SystemExit('请启用断言')
    p=argparse.ArgumentParser()
    p.add_argument('--rounds',type=int,default=4)
    args=p.parse_args()
    current=harness.BIN
    for i in range(args.rounds):
        run(current,'current',i)
