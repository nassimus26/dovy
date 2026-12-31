# race_span.py PORT SEED SECS: reads by an index, counts by it and joins by it beside writers that move, add and delete rows.
# Two rows of a pair always move together, with the same n: a reader sees both or none, and a client sees its own commit at once.
import sys,time,random,threading
src=open('/tmp/w/cluster_run.py').read().split("def clients(")[0]; exec(src)
class Q(Pg):
    def query(self,s):
        r,e=Pg.query(self,s)
        if e: raise RuntimeError(e)
        return r
P=int(sys.argv[1]); seed=int(sys.argv[2]); T=float(sys.argv[3]); K=6; PAIRS=12; L=threading.Lock(); bad=[]; cnt={}
g=Q(P)
for s in ("drop table a","drop table b","drop table c","drop table d"):
    try: g.query(s)
    except Exception: pass
g.query("create table a (id bigserial primary key, pair bigint, who bigint, n bigint)"); g.query("create index a_who on a (who)")
g.query("create table b (id bigserial primary key, who bigint, n bigint)"); g.query("create index b_who on b (who)")
for p in range(PAIRS): g.query(f"insert into a (pair, who, n) values ({p}, {p%K}, 0), ({p}, {p%K}, 0)")
for w in range(K): g.query(f"insert into b (who, n) values ({w}, 0), ({w}, 0)")
g.query("create table c (id bigint primary key, n bigint)"); g.query("insert into c values "+",".join(f"({i}, 0)" for i in range(1,41)))
g.query("create table d (id bigserial primary key, tag bigint)"); g.query("insert into d (tag) values "+",".join(f"({-(i//2)})" for i in range(2,62)))
def note(k):
    with L: cnt[k]=cnt.get(k,0)+1
def wrong(m):
    with L:
        if len(bad)<4: bad.append(m)
end=time.time()+T
def writer(i):
    R=random.Random(seed*100+i); c=Q(P); mine=[p for p in range(PAIRS) if p%4==i]; n=0
    while time.time()<end:
        if R.random()<.25:
            # The last rows of a table that grows: a pair is there whole, and at once for who wrote it.
            n+=1; v=n*10+i
            try:
                c.query(f"insert into d (tag) values ({v}), ({v})"); m=int(c.query(f"select max(id) from d where tag = {v}")[0][0])
                got=c.query("select id, tag from d order by id desc limit 20")
                if int(got[0][0])<m or (len([x for x in got if int(x[1])==v])!=2 and int(got[-1][0])<m-1): wrong(f"own last rows: {v} {m} {got}")
                if R.random()<.3: c.query(f"delete from d where tag = {v}")
            except Exception as e: note('refused '+str(e)[:40])
            note('grow'); continue
        p=R.choice(mine); n+=1; w=R.randrange(K); k=R.random(); v=n*10+i
        if k<.4: ss=[f"update a set who = {w}, n = {v} where pair = {p}"]
        elif k<.6: ss=["begin",f"delete from a where pair = {p}",f"insert into a (pair, who, n) values ({p}, {w}, {v}), ({p}, {w}, {v})","commit"]
        elif k<.7: ss=["begin",f"update a set n = -1 where pair = {p}","rollback"]; v=None
        elif k<.9: ss=[f"update b set n = {v} where who = {w}"]; v=None
        elif k<.95: ss=[f"update a set n = {v} where pair = {p}"]; w=None
        else:
            # Two rows side by side: changed, gone or back, always both.
            x=R.randrange(5)*8+2*i+1; w=None
            ss=R.choice([[f"update c set n = {v} where id between {x} and {x+1}"],[f"delete from c where id between {x} and {x+1}"],[f"insert into c values ({x}, {v}), ({x+1}, {v}) on conflict (id) do update set n = excluded.n"]])
        try:
            for s in ss: c.query(s)
            note('write')
            if v is not None and w is not None:
                r=[x for x in c.query(f"select n, pair from a where who = {w}") if int(x[1])==p]
                if len(r)!=2 or any(int(x[0])!=v for x in r): wrong(f"own commit: pair {p} who {w} n {v}, read {r}")
        except Exception as e:
            note('refused '+str(e)[:40])
            try: c.query("rollback")
            except Exception: c=Q(P)
def reader(i):
    R=random.Random(seed*977+i); c=Q(P)
    while time.time()<end:
        w=R.randrange(K); k=i%4
        if R.random()<.3:
            r=c.query("select id, tag from d order by id desc limit 20"); d={}
            if len(r)!=20 or any(int(a[0])<=int(b[0]) for a,b in zip(r,r[1:])): wrong(f"last rows: {r}")
            for a,b in r: d.setdefault(b,[]).append(int(a))
            # Only the pair that the end of the page cuts may be half.
            if [t for t,x in d.items() if len(x)!=2 and int(r[-1][0]) not in x]: wrong(f"half of d: {r}")
            note('last')
        if k==0:
            r=c.query(f"select pair, n from a where who = {w}"); d={}
            for a,b in r: d.setdefault(a,[]).append(b)
            if any(len(x)!=2 or x[0]!=x[1] for x in d.values()): wrong(f"half a pair: {r}")
            note('index')
        elif k==1:
            r=int(c.query(f"select count(*) from a where who = {w}")[0][0])
            if r%2: wrong(f"odd count {r}")
            note('count')
        elif k==3:
            x=R.randrange(16)*2+1; m=R.choice([2,6,8]); d={}
            r=c.query(R.choice([f"select id, n from c where id between {x} and {x+m-1}",f"select id, n from c where id >= {x} order by id limit {m}",f"select id, n from c where id < {x+m} order by id desc limit {m}"]))
            for a,b in r: d.setdefault((int(a)+1)//2,[]).append(b)
            if any(len(y)!=2 or y[0]!=y[1] for y in d.values()): wrong(f"half of c: {r}")
            note('span')
        else:
            r=c.query(f"select a.pair, a.n, b.n from a join b on b.who = a.who where a.who = {w}"); d={}
            if len({x[2] for x in r})>1: wrong(f"half of b: {r}")
            for x in r: d.setdefault(x[0],[]).append(x[1])
            if any(len(x)!=4 or len(set(x))!=1 for x in d.values()): wrong(f"join: {r}")
            note('join')
ts=[threading.Thread(target=writer,args=(i,)) for i in range(4)]+[threading.Thread(target=reader,args=(i,)) for i in range(8)]
for t in ts: t.start()
for t in ts: t.join()
n=int(g.query("select count(*) from a")[0][0]); m=sum(len(g.query(f"select n, pair from a where who = {w}")) for w in range(K))
print("seed",seed,"OK" if not bad and n==m==2*PAIRS else "BAD",n,m,cnt,bad)
