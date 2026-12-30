"""Compare durable SQLite writes with the same 4 MiB WAL checkpoint budget.
Test data only. No connection to existing workspaces or engine settings.
"""
from harness import *
import sqlite3,statistics,math
def test(page):
    with tempfile.TemporaryDirectory(dir=ROOT/'.build/native',prefix='sqlite-') as home:
        path=Path(home)/'index.sqlite'
        db=sqlite3.connect(path)
        db.executescript(f"""
            PRAGMA page_size={page};
            PRAGMA journal_mode=WAL;
            PRAGMA synchronous=FULL;
            PRAGMA wal_autocheckpoint={4*1024*1024//page};
            CREATE TABLE status (id TEXT PRIMARY KEY, data TEXT);
            CREATE TABLE edits (film TEXT, revision INTEGER, data TEXT, PRIMARY KEY(film,revision));
            CREATE TABLE versions (id TEXT PRIMARY KEY, version INTEGER);
            INSERT INTO versions VALUES ('test',0);
            INSERT INTO status VALUES ('test','');
        """)
        def measure(kind,count,body):
            samples=[]
            before=time.monotonic_ns()
            for n in range(count):
                start=time.monotonic_ns()
                with db:body(n)
                samples.append(round((time.monotonic_ns()-start)/1e6,3))
            total=(time.monotonic_ns()-before)/1e6
            emit(pageBytes=page,case=kind,count=count,elapsedMs=round(total,2),
                 medianMs=statistics.median(samples),p95Ms=sorted(samples)[math.ceil(count*.95)-1],
                 databaseBytes=path.stat().st_size,walBytes=Path(str(path)+'-wal').stat().st_size)
        def save(n):
            db.execute("INSERT INTO edits VALUES ('test',?,?)",(n,'x'*82080))
            db.execute("UPDATE versions SET version=? WHERE id='test'",(n,))
            db.execute("DELETE FROM edits WHERE revision<?",(n-39,))
        measure('progress',400,lambda n:db.execute("UPDATE status SET data=? WHERE id='test'",(str(n)+'x'*512,)))
        measure('project',120,save)
        assert db.execute("SELECT count(*) FROM edits").fetchone()==(40,)
        assert db.execute("PRAGMA integrity_check").fetchone()==('ok',)
        db.close()
if __name__=='__main__':
    for page in [4096,8192,16384,32768,32768,16384,8192,4096]:test(page)
