# Random select, update, delete and joins with values of every kind (quoted, plain, as parameters of
# each type), on Dovy-DB and PostgreSQL; after each write the whole tables are compared.
# kindfuzz.py DOVYPORT PGPORT SEED ROUNDS STATEMENTS
import sys,random,struct,re
from cl import C
OID={"none":0,"int4":23,"int8":20,"float8":701,"text":25,"varchar":1043,"bool":16}
class P(C):
    def pq(s,t,args):
        def f():
            b=b"\0\0\0\0"+struct.pack("!h",len(args))
            for a,_ in args: b+=struct.pack("!i",-1) if a is None else struct.pack("!i",len(a.encode()))+a.encode()
            s.k.sendall(s.m(b"P",b"\0"+t.encode()+b"\0"+struct.pack("!h",len(args))+b"".join(struct.pack("!i",OID[o]) for _,o in args))+s.m(b"B",b+b"\0\0")+s.m(b"E",b"\0\0\0\0\0")+s.m(b"S",b"")); return s.till()
        return s.safe(f)
D=P(int(sys.argv[1])); G=P(int(sys.argv[2])); R=random.Random(int(sys.argv[3])); D.k.settimeout(15)
KIND={"id":"i","n":"i","x":"i","f":"f","b":"b","t":"t"}
A=[]
def val(k):
    if R.random()<.04: return "null"
    wild=R.random()
    if k=="i":
        v=str(R.randint(-2,9)); ty=["none","int4","int8"]
        if wild<.10: return R.choice(["2.0","3.5","-1.0","1e0"])
        if wild<.13: return R.choice(["'abc'","''","'2.5'","'1 2'","'99999999999999999999'","'NaN'","'inf'","'-Infinity'","'.5'","'1e400'"])
        if wild<.17: v=" "+v+" "; return "'"+v+"'"
    elif k=="f":
        v=R.choice(["1.5","-0.5","2","2.0","0","-0","3.25","1e0",".5","1e3"]); ty=["none","float8"]
        if wild<.2: return R.choice(["'abc'","''","'NaN'","'-inf'","' Infinity '","'.5'","'1e400'","'5.'"])
    elif k=="b":
        v=R.choice(["true","false","true","false","t","f"]); ty=["none","bool"]
        if wild<.06: return R.choice(["'abc'","'2'"])
        if len(v)==1 or R.random()<.4: return "'"+R.choice([v,"yes","no","on","off","1","0","TRUE"])+"'"
    else:
        v=R.choice(["","a","1","2","3"," 2 ","2.0","true","é"]); ty=["none","text","varchar"]
        if R.random()<.7: return "'"+v+"'"
    if use and R.random()<.5:
        A.append((v,R.choice(ty))); return "$%d"%len(A)
    if R.random()<.5 and k!="t": return "'"+v+"'"
    return v if k!="t" else "'"+v+"'"
def cond(p="",d=0):
    c=R.choice(list(KIND)); k=KIND[c]; r=R.random(); e=p+c
    if k=="i" and r<.08: e=f"{p}{c} + 1"
    if k=="i" and r>.97: e=f"-{p}{c}"
    if d<2 and R.random()<.3: return R.choice(["(%s or %s)","%s and %s"])%(cond(p,d+1),cond(p,d+1))
    if R.random()<.07: return f"not ({cond(p,d+1)})"
    r=R.random()
    if r<.5: return f"{e} {R.choice(['=','=','=','<>','<','<=','>','>='])} {val(k)}"
    if r<.6: return f"{val(k)} {R.choice(['=','<>','<','>='])} {e}"
    if r<.76: return f"{e} {R.choice(['','not '])}in ({', '.join(val(k) for _ in range(R.randint(1,4)))})"
    if r<.88: return f"{e} between {val(k)} and {val(k)}"
    if r<.93: return f"case when {e} = {val(k)} then true else false end"
    if r<.96: return f"{e} is {R.choice(['','not '])}null"
    c2=R.choice(["id","n","x","f"]); return f"{p}{R.choice(['id','n','x','f'])} {R.choice(['=','<','<>'])} {p}{c2}"
def w(p=""): return " where "+cond(p)
def row(i): 
    def lit(k):
        return R.choice({"i":["1","2","3","null","0","'4'","7","-1"],"f":["1.5","2","null","'-0.5'","0","3.25"],"b":["true","false","null","'t'"],"t":["'a'","'1'","'2'","null","''","'true'"]}[k])
    return f"({i}, "+", ".join(lit(KIND[c]) for c in ("n","x","f","b","t"))+")"
def norm(r,sel):
    if "ERR" in r: return "ERR "+re.search(r"ERR (\w+)",r)[1]
    r=r.replace("-0.0","0").replace("-0|","0|")
    m=re.match(r"(.*?)(\[SELECT \d+\].*)$",r,re.S)
    return "\n".join(sorted(m[1].split(" ")))+m[2] if sel and m else r
def both(s,args=None,sel=False):
    out=[]
    for c in (D,G): out.append(norm(c.pq(s,args) if args else c.q(s),sel))
    return out
bad=soft=n=0
for rnd in range(int(sys.argv[4])):
    log=[]
    def fill():
        st=R.choice([""," with (storage = columns)"])
        q=["rollback","drop table if exists a","drop table if exists c"]+[f"create table {t} (id bigint primary key, n int, x int, f double precision, b boolean, t text)" for t in "ac"]
        for i in q: G.q(i); D.q(i+st if i.startswith("create") else i)
        q=[f"insert into {t} values "+", ".join(row(i) for i in range(R.randint(3,12))) for t in "ac"]
        if R.random()<.6: q.insert(0,"create index ax on a (x)")
        if R.random()<.3: q.append("create index at on a (t)")
        if R.random()<.3: q.append("create unique index af on a (n, id)")
        for i in q:
            r=both(i)
            if r[0]!=r[1]: ("0A000" in r[0] or "ERR" not in r[0]) or print("fill",i,r)
        log[:]=[st]+q
    fill()
    for i in range(int(sys.argv[5])):
        n+=1; use=R.random()<.4; A.clear(); k=R.random(); sel=False
        if k<.40:
            c=R.choice(["n","x","f","b","t"]); s=f"update a set {c} = {val(KIND[c])}{', x = x + 1' if c!='x' and R.random()<.3 else ''}{w()}"
        elif k<.62: s="delete from a"+w()
        elif k<.68: s=R.choice(["begin","savepoint s","rollback to s","commit","rollback"])
        elif k<.74: use=False; s=f"insert into a values {row(R.randint(0,14))} on conflict {R.choice(['do nothing','(id) do update set x = excluded.x','(id) do update set n = 5 where a.n = '+val('i')])}"
        elif k<.84: s="select * from a"+w(); sel=True
        elif k<.90: s=f"select count(*), sum(n), min(x), max(t) from a"+w()
        else:
            j=R.choice(["join","left join"]); on=R.choice(["a.n = c.n","a.x = c.id","a.f = c.n","c.f = a.f","a.t = c.t","a.b = c.b","a.id = c.f"]); s=f"select a.id, c.id from a {j} c on {on}"+w("a."); sel=True
        a,b=both(s,list(A) or None,sel); log.append(s+(" -- "+str(A) if A else ""))
        ok=a==b
        if s=="begin" and "25P02" in b: both("rollback"); continue
        if a=="ERR 22P02" and re.search(r"in \([^)]*\b\d\.\d|in \([^)]*1e0",s): fill(); continue
        if "42804" in a: fill(); continue
        if not ok and a.startswith("ERR 2") and b.startswith("ERR 2") : ok=True
        if not ok and re.match("ERR 22P02|ERR 22003",b) and "ERR" not in a: soft+=1; re.search(r"(UPDATE|DELETE) [1-9]",a) and print("soft",log[-1],a); fill(); continue
        if ok and not s.startswith("select"):
            a,b=both("select * from a",None,True)
            ok=a==b or "25P02" in a+b and a[:9]==b[:9]
        if not ok:
            bad+=1; print("== round",rnd,"st",i,log[0],"|",log[-1],"\n  dovy",a[:300].replace("\n"," "),"\n  pg  ",b[:300].replace("\n"," "),flush=True)
            open(f"/tmp/dbf/klog{sys.argv[3]}_{rnd}.sql","w").write(";\n".join(log)); break
print("statements",n,"different",bad,"refused by PostgreSQL only",soft)
