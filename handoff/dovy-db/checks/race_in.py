# Inserts done in one step against transactions that hold the same keys: for each key,
# confirmed inserts less confirmed deletes is 1 or 0, as the table says at the end.
# race_in.py PORT SEED SECONDS
import sys,random,threading,time,re
from cl import C
P=int(sys.argv[1]); seed=int(sys.argv[2]); T=float(sys.argv[3]); K=60
A=C(P)
for s in ["drop table if exists rin","create table rin (id bigint primary key, code text unique, w bigint)","create index rin_w on rin (w)"]: A.q(s)
lock=threading.Lock(); bal={}; stats={}
def note(d):
    with lock:
        for k,n in d.items(): bal[k]=bal.get(k,0)+n
def tag(k,ok):
    with lock: stats[(k,ok)]=stats.get((k,ok),0)+1
def work(i):
    R=random.Random(seed*100+i); c=C(P); end=time.time()+T
    ok=lambda r: "ERR" not in r
    while time.time()<end:
        x=R.random(); n=R.choice([1,1,2,5]); ks=R.sample(range(K),n)
        rows=", ".join(f"({k}, 'c{k}', {R.randint(0,9)})" for k in ks)
        if x<.5:
            c.rows=[]; r=c.q(f"insert into rin values {rows}"); tag("ins",ok(r))
            if ok(r): note({k:1 for k in ks})
        elif x<.75:
            k=ks[0]; c.rows=[]; r=c.q(f"delete from rin where id = {k} returning id")
            if ok(r) and '[DELETE 1]' in r: note({k:-1})
            tag("del",ok(r))
        else:
            d={}; c.q("begin"); good=True
            for k in ks:
                c.rows=[]
                if R.random()<.6: r=c.q(f"insert into rin values ({k}, 'c{k}', 1)"); d[k]=d.get(k,0)+1
                else:
                    r=c.q(f"delete from rin where id = {k} returning id")
                    if ok(r) and '[DELETE 1]' in r: d[k]=d.get(k,0)-1
                if not ok(r): good=False; break
                if R.random()<.3: time.sleep(.002)
            if good and R.random()<.7:
                r=c.q("commit"); tag("txn",ok(r))
                if ok(r): note(d)
            else: c.q("rollback"); tag("back",True)
ts=[threading.Thread(target=work,args=(i,)) for i in range(8)]
[t.start() for t in ts]; [t.join() for t in ts]
def rows(q): return [w for w in re.sub(r"\[.*","",A.q(q)).split()]
have=set(rows("select id from rin order by id"))
want={str(k) for k,n in bal.items() if n==1}; odd={k:n for k,n in bal.items() if n not in (0,1)}
byw=len(rows("select id from rin where w >= 0 order by w")); codes=sum(len(rows(f"select id from rin where code = 'c{k}'")) for k in range(K))
print("odd",odd,"missing",want-have,"extra",have-want,"rows",len(have),"by index",byw,"by code",codes,stats)
