# Every pair of a column's type and a value, in each operator, simple and as a parameter, on Dovy-DB and PostgreSQL.
import sys,struct,re
from cl import C
OID={"none":0,"text":25,"varchar":1043,"int4":23,"int8":20,"float8":701,"numeric":1700,"bool":16,"date":1082,"timestamp":1114,"uuid":2950}
class P(C):
    def pq(s,t,args):
        def f():
            b=b"\0\0\0\0"+struct.pack("!h",len(args))
            for a,_ in args: b+=struct.pack("!i",-1) if a is None else struct.pack("!i",len(a))+a.encode()
            s.k.sendall(s.m(b"P",b"\0"+t.encode()+b"\0"+struct.pack("!h",len(args))+b"".join(struct.pack("!i",OID[o]) for _,o in args))+s.m(b"B",b+b"\0\0")+s.m(b"E",b"\0\0\0\0\0")+s.m(b"S",b"")); return s.till()
        return s.safe(f)
D=P(int(sys.argv[1])); G=P(int(sys.argv[2]))
T={"n":"integer","b":"bigint","f":"double precision","c":"numeric","t":"text","o":"boolean","d":"date","s":"timestamp","u":"uuid"}
U="0000000%d-1111-2222-3333-444444444444"
S=["drop table if exists ty","create table ty (id int primary key, "+", ".join(k+" "+v for k,v in T.items())+")"]+[f"insert into ty values ({i},{i},{i},{i},{i},'{i}',{['false','true'][i%2]},'2026-01-0{i}','2026-01-0{i} 10:00:00','{U%i}')" for i in (1,2,3)]
for c in (D,G):
    for q in S:
        r=c.q(q.replace('u uuid','u text') if c is D else q)
        if "ERR" in r: print(c.p,q,r); sys.exit()
V=["'2'","2","2.0","'2.0'","2.5","'2.5'","true","'true'","'t'","'2026-01-02'","'2026-01-02 10:00:00'","'2026-01-02T10:00:00'",f"'{U%2}'","date '2026-01-02'","'abc'","null","'yes'","' 2 '"]
same=0; bad={}
def norm(r,q):
    if "ERR" in r: return "ERR "+re.search(r"ERR (\w+)",r)[1]
    return " ".join(sorted(r.split("[")[0].split()))+"["+r.split("[")[1] if "[" in r else r
ops=["{c} = {v}","{c} <> {v}","{c} < {v}","{c} >= {v}","{v} = {c}","{c} in ({v}, {v})","{c} not in ({v})","{c} between {v} and {v}"]
def cmp(q,args=None):
    global same
    a,b=[norm(c.q(q) if args is None else c.pq(q,args),q) for c in (D,G)]
    if a==b: same+=1; return
    k=("rows differ" if "ERR" not in a+b else "dovy error" if "ERR" in a and "ERR" not in b else "pg error, dovy "+("answers" if "ERR" not in a else "other error"))
    bad.setdefault(k,[]).append((q,args,a,b))
for col in T:
    for v in V:
        for o in ops: cmp("select id from ty where "+o.format(c=col,v=v))
        cmp(f"select id from ty where {col} = {v} or id = 3")
    for v,o in [("2",x) for x in ("none","text","varchar","int4","int8","float8","numeric")]+[("true",x) for x in ("none","text","varchar","bool")]+[("2026-01-02",x) for x in ("none","text","varchar","date","timestamp")]+[(U%2,x) for x in ("none","varchar","uuid")]+[("2.5","none"),("2.5","float8"),("abc","none")]:
        for op in ["{c} = $1","{c} <> $1","{c} > $1","$1 = {c}","{c} in ($1,$1)","{c} between $1 and $1"]: cmp("select id from ty where "+op.format(c=col),[(v,o)])
for x in T:
    for y in T: cmp(f"select a.id, b.id from ty a join ty b on a.{x} = b.{y}"); cmp(f"select id from ty where {x} = {y}")
print("same",same)
for k,l in bad.items():
    print("==",k,len(l))
    for q,a,x,y in l[:int(sys.argv[3])]: print("  ",q,a or "","\n      dovy",x,"| pg",y)
