# Random spans and pages of a primary key and of a unique column with nulls, on Dovy-DB and
# on PostgreSQL, with writes and transactions between them; for reads, updates, deletes, joins.
# keyfuzz.py DOVYPORT PGPORT SEED ROUNDS STATEMENTS
import sys,random,re
from cl import C
D=C(int(sys.argv[1])); G=C(int(sys.argv[2])); R=random.Random(int(sys.argv[3])); bad=0; n=0
D.k.settimeout(20)
E=[2**63-1,-2**63,2**62,-2**63+1,2**63-2]
def v(): return R.choice(E) if R.random()<.03 else R.randint(-60,60) if R.random()<.8 else R.randint(-3000,3000)
def span(c):
    a,b=v(),v(); 
    if a>b and R.random()<.9: a,b=b,a
    return R.choice([f"{c} between {a} and {b}",f"{c} > {a}",f"{c} >= {a}",f"{c} < {a}",f"{c} <= {b}",f"{c} = {a}",f"{c} > {a} and {c} < {b}",f"{c} >= {a} and {c} <= {b} and {c} <> {v()}",f"{c} in ({a}, {b}, {v()})",f"{c} > {a} and w = {R.randint(0,4)}",f"w = {R.randint(0,4)}",f"{c} is not null",f"{c} between {a} and {b} or {c} = {v()}"])
def both(q,order):
    global bad,n
    n+=1; a,b=D.q(q),G.q(q)
    def norm(x):
        return x if order else sorted(x.split(" "))
    if norm(a)!=norm(b) and not (a[:5]=="ERROR" and b[:5]=="ERROR"):
        bad+=1
        if bad<8: print("DIFFERENT",q,"\n  dovy",a[:300],"\n  pg  ",b[:300])
for r in range(int(sys.argv[4])):
    ix=R.random()<.3
    for q in ["drop table if exists kf","drop table if exists kg","create table kf (id bigint primary key, u bigint unique, w int, t text)","create table kg (id bigint primary key, k bigint)"]+(["create index kf_w on kf (w)"] if ix else [])+["insert into kf select i, case when i % 6 = 0 then null else i * 7 end, i % 5, 'r' || i from generate_series(-40,40) i" if 0 else "insert into kf values "+",".join(f"({i},{'null' if i%6==0 else i*7},{i%5},'r{i}')" for i in range(-40,40+R.choice([0,0,2500])))]: 
        a,b=D.q(q),G.q(q)
    tx=False
    for _ in range(int(sys.argv[5])):
        x=R.random(); c=R.choice(["id","id","u"])
        if x<.30:
            d=R.choice([""," desc"]); s=R.choice(["id, u","u, t, w","*","id"]) if c=="id" else "u"
            if c=="u" and d==" desc": wh=f"where u is not null and {span('u')}"
            else: wh=R.choice(["",f"where {span(c)}"])
            both(f"select {s} from kf {wh} order by {c}{d} limit {R.choice([1,3,20,50])}{R.choice(['',' offset 2'])}",True)
        elif x<.45: both(f"select id, u, t from kf where {span(c)}",False)
        elif x<.55: both(f"select {R.choice(['count(*)','count(*), min(id)','sum(w)','count(u)'])} from kf where {span(c)}",True)
        elif x<.62: both(f"select g.id, f.id, f.t from kg g join kf f on f.{c} = g.k where g.id < {v()}",False)
        elif x<.72: both(f"update kf set w = w + 1, t = 'x' where {span(c)}",True)
        elif x<.76: both(f"update kf set id = id + 100000 where {span(c)} and id between -100 and 100",True)
        elif x<.82: both(f"delete from kf where {span(c)} and w = {R.randint(0,4)}",True)
        elif x<.90: both(f"insert into kf values ({v()}, {R.choice(['null',v()])}, {R.randint(0,4)}, 'n') on conflict do nothing",True)
        elif x<.93: both(f"insert into kg values ({R.randint(0,30)}, {v()}) on conflict (id) do update set k = excluded.k",True)
        elif tx: both(R.choice(["commit","rollback"]),True); tx=False
        else: both(R.choice(["begin","begin isolation level repeatable read"]),True); tx=True
    if tx: both("rollback",True)
    both("select * from kf order by id",True)
print("rounds",sys.argv[4],"statements",n,"different",bad)
