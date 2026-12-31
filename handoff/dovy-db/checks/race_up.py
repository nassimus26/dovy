# race_up.py PORT SEED SECS: many-row upserts in one step beside ordinary transactions, plain updates and deletes on the same few rows: no change is lost or done twice
import sys,time,random,threading
src=open('/tmp/w/cluster_run.py').read().split("def clients(")[0]; exec(src)
class Q(Pg):
    def query(self,s):
        r,e=Pg.query(self,s)
        if e: raise RuntimeError(e)
        return r
P=int(sys.argv[1]); seed=int(sys.argv[2]); T=float(sys.argv[3]); K=30; L=threading.Lock(); tot=[0]; cnt={}; odd=[]
g=Q(P)
try: g.query("drop table s")
except Exception: pass
g.query("create table s (id bigint primary key, n bigint, w bigint)")
if seed%2: g.query("create index s_w on s (w)")
def add(op,n):
    with L: tot[0]+=n; cnt[op]=cnt.get(op,0)+1
def fail(op,e):
    m=str(e); c=[x for x in('40P01','40001','55P03') if x in m]
    with L: cnt[op+' '+(c[0] if c else 'ERR')]=cnt.get(op+' '+(c[0] if c else 'ERR'),0)+1
    if not c and len(odd)<3: odd.append(m[:200])
end=time.time()+T
def run(i):
    R=random.Random(seed*100+i); c=Q(P)
    while time.time()<end:
        k=R.random(); ids=R.sample(range(K),R.randint(1,8))
        if R.random()<.5: ids.sort()
        try:
            if k<.4:
                op='upsert'; e=(lambda x:f"{x//7} * 7 + {x%7}") if R.random()<.5 else str
                c.query("insert into s values "+",".join(f"({e(x)}, 1, {R.randrange(5)})" for x in ids)+" on conflict (id) do update set n = s.n + 1, w = excluded.w"); add(op,len(ids))
            elif k<.65:
                op='txn'; c.query("begin"); x=sorted(ids)[:3]; n=0
                for a in x:
                    if R.random()<.5: c.query(f"select n from s where id = {a} for update")
                    c.query(f"insert into s values ({a}, 1, 0) on conflict (id) do update set n = s.n + 1") if R.random()<.5 else c.query(f"insert into s values ({a}, 1, 1) on conflict (id) do update set n = s.n + 1, w = 9")
                    n+=1
                if R.random()<.7: c.query("commit"); add(op,n)
                else: c.query("rollback"); add('back',0)
            elif k<.85:
                op='plain'; r=c.query(f"update s set n = n + 1 where id = {ids[0]} returning n"); add(op,len(r))
            else:
                op='del'; r=c.query(f"delete from s where id = {ids[0]} returning n"); r=r; add(op,-sum(int(x[0]) for x in r))
        except Exception as e:
            fail(op,e)
            try: c.query("rollback")
            except Exception: c=Q(P)
ts=[threading.Thread(target=run,args=(i,)) for i in range(10)]
for t in ts: t.start()
for t in ts: t.join()
r=g.query("select count(*), sum(n) from s"); r=r
a=int(r[0][1] or 0); w=[int(g.query(f"select count(*) from s where w = {x}")[0][0]) for x in range(10)]
print("seed",seed,"OK" if a==tot[0] and sum(w)==int(r[0][0]) and not odd else "BAD","sum",a,"expected",tot[0],"rows",r[0][0],"by w",sum(w),cnt,odd)
