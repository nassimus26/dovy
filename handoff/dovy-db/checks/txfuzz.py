# The same random statements on Dovy-DB and on PostgreSQL.
# Long transactions: nearly every statement reads over the transaction's own writes, with
# savepoints and rollbacks to them; after each end the whole tables are compared.
# txfuzz.py DOVYPORT PGPORT SEED ROUNDS STATEMENTS
import sys,random,struct,re
from cl import C
class P(C):
    # A named prepared statement, kept and run again with other text parameters.
    names=None
    def pq(s,t,args):
        s.names=s.names or {}
        o=b""
        if t not in s.names:
            s.names[t]=("s%d"%R.randint(0,10**15)).encode(); o+=s.m(b"P",s.names[t]+b"\0"+t.encode()+b"\0\0\0")
        n=s.names[t]; b=b"\0"+n+b"\0\0\0"+struct.pack("!h",len(args))
        for a in args: b+=struct.pack("!i",-1) if a is None else struct.pack("!i",len(str(a)))+str(a).encode()
        def f():
            s.k.sendall(o+s.m(b"B",b+b"\0\0")+s.m(b"E",b"\0\0\0\0\0")+s.m(b"S",b"")); r=s.till()
            if "ERR" in r and o: s.names.pop(t,None)
            return r
        return s.safe(f)
D=P(int(sys.argv[1])); G=P(int(sys.argv[2])); R=random.Random(int(sys.argv[3])); bad=0
D.k.settimeout(8)
def num(): return R.choice([R.randint(-4,12)]*8+[R.randint(-40,60)]*3+[2**62,-2**63,2**63-1,0])
def txt(): return "'"+R.choice(["","a","ab","abc","b","a b","B","é","aa","z","a"*20])+"'"
def cond(a=""):
    c=a+R.choice(["id"]*4+["n","n","u"]); k=R.randint(0,13)
    if k<3: return f"{c} = {num()}"
    if k==3: return f"{c} in ({','.join(str(num()) for _ in range(R.randint(1,5)))})"
    if k==4: return f"{c} between {num()} and {num()}"
    if k==5: return f"{c} {R.choice(['<','>','<=','>=','<>'])} {num()}"
    if k==6: return f"{c} {R.choice(['<','>','<=','>=','='])} {R.choice(['1.5','-0.5','3.0','2 + 1','7 - 9','1e3',"'3'","' 7'","'-2'"])}"
    if k==7: return f"{a}g {R.choice(['<','>','<=','>=','='])} {txt()}"
    if k==8: return f"{c} is {R.choice(['','not '])}null"
    if k==9: return f"({cond(a)} or {cond(a)})"
    if k==10: return f"not ({cond(a)})"
    if k==11: return f"{num()} {R.choice(['<','>','='])} {c}"
    return f"{cond(a)} and {cond(a)}"
def where(a=""): return "" if R.random()<.12 else " where "+cond(a)
def row(n=None): return f"({num() if n is None else n}, {R.choice([txt(),txt(),'null'])}, {R.choice([str(num()),'null'])}, {R.choice([str(num()),'null','null'])})"
def stmt():
    k=R.random()
    if k<.18:
        s="insert into t (id, g, n, u) values "+", ".join(row() for _ in range(R.choice([1,1,2,3,6])))
        c=R.random()
        if c<.25: s+=" on conflict do nothing"
        elif c<.4: s+=" on conflict (id) do update set n = excluded.n, g = t.g"
        elif c<.5: s+=" on conflict (id) do update set n = t.n + 1"
        elif c<.55: s+=" on conflict (u) do update set n = 5"
        if R.random()<.2: s+=" returning id, n"
        return s,0
    if k<.22: return f"insert into sq (v) values "+", ".join(f"({num()})" for _ in range(R.randint(1,4))),0
    if k<.33:
        st=R.choice(["n = n + 1","g = 'zz'","n = null","id = id + 100","id = %s"%num(),"u = id","u = null, g = 'q'","id = -id","n = id, id = n"])
        return f"update t set {st}{where()}",0
    if k<.38: return f"delete from t{where()}",0
    if k<.42: return R.choice(["begin","begin","savepoint a","rollback to a","commit","rollback","commit"]),0
    if k<.44: return R.choice(["insert into p values (%s, %s)"%(num(),num()),"delete from p where id = %s"%num()]),0
    if k<.52: return f"select count(*), {R.choice(['min(id), max(n), count(g)','min(g), max(g), max(id)','max(g), max(u), min(n)'])} from t{where()}",0
    if k<.58: return f"select g, count(*), max(id) from t{where()} group by g",0
    if k<.72:
        s=f"select id, g, n from t{where()} order by id{R.choice([' desc',''])}"
        if R.random()<.85: s+=f" limit {R.choice([0,1,2,3,5,20])}"
        if R.random()<.4: s+=f" offset {R.choice([0,1,3,30])}"
        return s,1
    if k<.80:
        j=R.choice(["join","left join","join"]); on=R.choice(["t.id = p.tid","t.n = p.id","t.id = p.id","t.u = p.tid"])
        return f"select t.id, t.n, p.id, p.tid from t {j} p on {on} where {cond('t.')}",0
    if k<.84: return f"select a.id, b.id from t a {R.choice(['join','left join'])} t b on a.n = b.id{where('a.')}",0
    if k<.89: return "select id, v from sq order by id",1
    return f"select * from t{where()}",0
prep=["select id, n from t where id = $1","select g from t where u = $1","insert into t (id, g, n, u) values ($1, 'p', $2, null)","insert into k values ($1, $2) on conflict (id) do update set n = k.n + 1","insert into k values ($1, $2) on conflict do nothing","insert into k values ($1, $2)","select * from k where id = $1","delete from k where id = $1","update k set id = $2 where id = $1"]
def norm(r,ordered):
    r=re.sub(r"ERR (\w+) .*? ([ITE])$",r"ERR \1 \2",r) if "ERR" in r else r
    return r
def run(c,s,args,ordered):
    c.rows=[]
    r=c.q(s) if args is None else c.pq(s,args)
    if "ERR" in r: return "ERR "+re.search(r"ERR (\w+)",r)[1]+r[-2:]
    if not ordered and s.lower().startswith("select"):
        m=re.match(r"(.*?)(\[SELECT \d+\].*)$",r,re.S)
        if m: return " ".join(sorted(m[1].split(" ")))+m[2]
    if "returning" in s:
        m=re.match(r"(.*?)(\[INSERT.*)$",r,re.S)
        if m: return " ".join(sorted(m[1].split(" ")))+m[2]
    return r
SET=["drop sequence if exists s","drop table if exists p","drop table if exists t","drop table if exists k","drop table if exists sq","create table t (id bigint primary key, g text, n bigint, u bigint unique)","create table p (id bigint primary key, tid bigint references t (id) on delete cascade on update cascade)","create table k (id bigint primary key, n bigint)","create table sq (id serial primary key, v bigint)"]
TX=[0]; ST=[0]; ER=[0]
for rnd in range(int(sys.argv[4])):
    log=[]; ix=[x for x in ["create index tn on t (n)","create index tg on t (g)"] if R.random()<.6]
    for c in (D,G): c.q("rollback")
    for s in SET+ix: D.q(s); G.q(s); log.append(s)
    deep=[]; inside=False; since=0; done=[]
    def both(q,args=None,o=0):
        a=run(D,q,args,o); b=run(G,q,args,o); log.append(q if args is None else q+" -- "+str(args)); return a,b
    def differ(a,b,i):
        global bad
        bad+=1; print("== round",rnd,"st",i,"|",log[-1],"\n  dovy",a[:300],"\n  pg  ",b[:300],flush=True)
        open(f"/tmp/dbf/txlog{sys.argv[3]}_{rnd}.sql","w").write(";\n".join(log))
    WHOLE=["select * from t order by id","select * from p order by id","select * from k order by id","select id, u from t where u is not null order by u","select id, n from t where n between -4 and 12 order by n, id"]
    stop=False
    for i in range(int(sys.argv[5])):
        if not inside: both("begin"); inside=True; deep=[]; since=0
        since+=1
        if since>R.randint(30,120):
            both(R.choice(["commit","commit","rollback"])); inside=False; TX[0]+=1
            for w in WHOLE:
                a,b=both(w,None,1)
                if a!=b: differ(a,b,i); stop=True; break
            if stop: break
            continue
        k=R.random()
        if k<.06:
            n="s%d"%len(deep); deep.append(n); a,b=both("savepoint "+n)
        elif k<.10 and deep:
            j=R.randrange(len(deep)); a,b=both("rollback to "+deep[j]); deep=deep[:j+1]
        elif k<.12 and deep:
            j=R.randrange(len(deep)); a,b=both("release "+deep[j]); deep=deep[:j]
        elif k<.2: a,b=both(R.choice(WHOLE),None,1)
        else:
            if R.random()<.2: q=R.choice(prep); args=[num() if R.random()<.95 else None for _ in range(q.count("$"))]; o=0
            else:
                (q,o),args=stmt(),None
                while q.split()[0] in ("begin","savepoint","rollback","commit"): q,o=stmt()
            both("savepoint guard"); a,b=both(q,args,o); ST[0]+=1
            if "21000" in b or q.startswith("update t") and re.search("2350[25]",a+b):
                # A row changed twice by one statement; a unique key checked row by row.
                both("rollback to guard"); ER[0]+=1; continue
            if "ERR" in a and "ERR" in b: 
                both("rollback to guard"); ER[0]+=1
                if a[:9]==b[:9]or '23' in a and '23' in b or '21000' in b: continue
            else: both("release guard")
        if a!=b: differ(a,b,i); break
print("rounds",int(sys.argv[4]),"different",bad,"transactions",TX[0],"statements",ST[0],"refused by both",ER[0])
