# Random reads of spans of an index on Dovy-DB and on PostgreSQL, with writes,
# transactions and dropped indexes between them.
# spanfuzz.py DOVYPORT PGPORT SEED ROUNDS STATEMENTS
import sys,random,re
from cl import C
D=C(int(sys.argv[1])); G=C(int(sys.argv[2])); R=random.Random(int(sys.argv[3])); bad=0
D.k.settimeout(15)
E=[2**63-1,-2**63,2**62]
def num(): return R.choice([R.randint(-30,60)]*20+E)
def txt(): return "'"+R.choice(["","a","ab","abc","b","é","a b","z"*20])+"'"
def cond():
    k=R.random()
    if k<.25: return f"g = {txt()}"
    c=R.choice(["n"]*4+["w","id"]); a=num()
    if k<.4: return f"{c} = {a}"
    if k<.7: return f"{c} between {a} and {min(a+R.choice([0,1,5,20,200]),2**63-1)}"
    if k<.8: return f"{c} {R.choice(['<','>','<=','>='])} {num()}"
    if k<.9: return f"{c} >= {num()} and {c} < {num()}"
    return f"{c} > {num()} and {R.choice(['n','w','g is not null and id'])} < {num()}"
def stmt():
    k=R.random()
    if k<.12: return "insert into t (id, n, g, w, v) values "+", ".join(f"({num()}, {R.choice([num(),num(),'null'])}, {R.choice([txt(),txt(),'null'])}, {num()}, {R.choice([txt(),'null'])})" for _ in range(R.choice([1,2,8,40])))+" on conflict do nothing",0
    if k<.20: return f"update t set {R.choice(['n = %s'%num(),'w = w / 2','g = '+txt(),'n = null','v = '+txt(),'id = %s'%num() if R.random()<.2 else 'n = w'])} where {cond()}",0
    if k<.24: return f"delete from t where {cond()}",0
    if k<.30: return R.choice(["begin","begin","savepoint a","rollback to a","commit","rollback","commit"]),0
    if k<.31: return R.choice(["drop index if exists tn","create index if not exists tn on t (n)","alter table t add column if not exists x bigint default 7"]),0
    c=R.choice(["n","w","n","id"])
    if k<.36:
        # By the key, whose rows below zero lie after the others where rows are kept by it.
        return f"select {R.choice(['id','id, n','*','g, id'])} from t {R.choice(['','',f'where id > {num()}',f'where id < {num()}'])} order by id{R.choice([' desc',' desc',''])} limit {R.choice([1,2,5,30,1100])}{R.choice([' offset 1',' offset 7','',''])}",1
    if k<.42:
        a=num(); return f"select {c} from t where {c} between {a} and {min(a+R.choice([1,9,99]),2**63-1)} order by {c}{R.choice([' desc',''])} limit {R.choice([0,1,2,5,30,1100])}{R.choice([' offset 1',' offset 7','',''])}",1
    items=R.choice(["count(*)","count(*) as c, count(*)","id, n","n, id, n","id","*","v, id","g, id","g","w, v","id as a, g as b, n as c","count(n)","n + 1"])
    return f"select {items} from t {R.choice(['','','as q'])} where {cond()}",0
def run(c,s,o):
    c.rows=[]; r=c.q(s)
    if "ERR" in r: return "ERR "+re.search(r"ERR (\w+)",r)[1]+r[-2:]
    if not o and s.startswith("select"):
        m=re.match(r"(.*?)(\[SELECT \d+\].*)$",r,re.S)
        if m: return " ".join(sorted(m[1].split(" ")))+m[2]
    return r
for rnd in range(int(sys.argv[4])):
    log=[]
    for c in (D,G): c.q("rollback")
    for s in ["drop table if exists t","create table t (id bigint primary key, n bigint, g text, w bigint not null, v text)"]+[x for x in ["create index tn on t (n)","create index tg on t (g)","create index tw on t (w)"] if R.random()<.8]: D.q(s); G.q(s); log.append(s)
    if R.random()<.3:
        s="insert into t select i, i % 40, 'a', i, 'v' from generate_series(100, 1700) i"
        s="insert into t values "+", ".join(f"({i}, {i%40}, 'a', {i}, 'v')" for i in range(100,1700)); D.q(s); G.q(s); log.append(s)
    for i in range(int(sys.argv[5])):
        s,o=stmt(); a=run(D,s,o); b=run(G,s,o); log.append(s)
        if "21000" in b or s[:6] in("update","insert") and "ERR" in b: break
        if a.replace(' INDEX]',']')!=b.replace(' INDEX]',']'):
            bad+=1; print("== round",rnd,"st",i,"|",s,"\n  dovy",a[:300],"\n  pg  ",b[:300],flush=True); open(f"/tmp/dbf/span{sys.argv[3]}_{rnd}.sql","w").write(";\n".join(log)); break
print("rounds",int(sys.argv[4]),"different",bad)
