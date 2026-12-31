# Every way to write a row by its key, at once from 8 clients, alone and in transactions:
# the sum of `n` and the presence of each key must follow from what was confirmed.
# race_all.py PORT SEED SECONDS
import sys,random,threading,time,re
from cl import C
P=int(sys.argv[1]); seed=int(sys.argv[2]); T=float(sys.argv[3]); K=40
A=C(P)
IDX=seed%2==0
for s in ["drop table if exists ra","create table ra (id bigint primary key, n bigint not null, code text)"]+(["create index ra_n on ra (n)","alter table ra add constraint ra_c unique (code)"] if IDX else []): print(A.q(s),end=" ")
lock=threading.Lock(); bal={}; add=0; stats={}; unsure=0
def cnt(r):
    m=re.search(r"\[(INSERT 0|UPDATE|DELETE) (\d+)\]",r); return int(m[2]) if m else 0
def op(R,c):
    "one statement: (answer, key change, change of the sum of n)"
    x=R.random(); k=R.randrange(K); v=R.randint(1,9)
    if x<.2:
        r=c.q(f"insert into ra values ({k}, {v}, 'c{k}')"); n=cnt(r); return r,k,n,n*v
    if x<.35:
        r=c.q(f"insert into ra values ({k}, {v}, 'c{k}') on conflict (id) do nothing"); n=cnt(r); return r,k,n,n*v
    if x<.5:
        r=c.q(f"insert into ra values ({k}, {v}, 'c{k}') on conflict (id) do update set n = ra.n + {v} returning (select 1)") if R.random()<.0 else c.q(f"insert into ra values ({k}, {v}, 'c{k}') on conflict (id) do update set n = ra.n + {v}"); return r,k,None,cnt(r)*v
    if x<.75:
        r=c.q(f"update ra set n = n + {v} where id = {k}"); return r,k,0,cnt(r)*v
    r=c.q(f"delete from ra where id = {k} returning n"); n=cnt(r)
    return r,k,-n,-int(r.split()[0]) if n else 0
def note(l):
    global add
    with lock:
        for k,d,a in l:
            add+=a
            if d is None: bal[k]=None
            elif bal.get(k,0) is not None: bal[k]=bal.get(k,0)+d
def work(i):
    global unsure
    R=random.Random(seed*100+i); c=C(P); end=time.time()+T
    while time.time()<end:
        if R.random()<.6:
            r,k,d,a=op(R,c); e=re.search(r"ERR (\w+)",r); stats[e and e[1]]=stats.get(e and e[1],0)+1
            if r in("WAITS","CLOSED"): unsure+=1
            elif not e: note([(k,d,a)])
        else:
            l=[]; c.q("begin"); good=True
            for _ in range(R.randint(1,3)):
                r,k,d,a=op(R,c)
                if "ERR" in r or r in("WAITS","CLOSED"): good=False; break
                l.append((k,d,a))
                if R.random()<.2: time.sleep(.001)
            if good and R.random()<.75:
                r=c.q("commit")
                if "[COMMIT]" in r: note(l)
                elif r in("WAITS","CLOSED"): unsure+=1
            else: c.q("rollback")
ts=[threading.Thread(target=work,args=(i,)) for i in range(8)]
[t.start() for t in ts]; [t.join() for t in ts]
def rows(q): return re.sub(r"\[.*","",A.q(q)).split()
ids=rows("select id from ra order by id"); total=rows("select coalesce(sum(n), 0) from ra")[0]; dup=rows("select id from ra group by id having count(*) > 1")
bn=len(rows("select id from ra where n > -1")); bc=sum(len(rows(f"select id from ra where code = 'c{k}'")) for k in range(K))
print("\nseed",seed,"BAD" if int(total)!=add or dup or bn!=len(ids) or bc!=len(ids) else "ok","sum",total,"confirmed",add,"rows",len(ids),bn,bc,"dup",dup,"unsure",unsure,stats)
