import psycopg
a=psycopg.connect("host=127.0.0.1 port=5601 user=dovy dbname=dovy",autocommit=True)
b=psycopg.connect("host=localhost port=5544 user=postgres dbname=two",autocommit=True)
def run(c,q,p=None,binary=False):
    try:
        r=c.cursor(binary=binary).execute(q,p); return [tuple(map(str,x)) for x in r.fetchall()] if r.description else "ok"
    except psycopg.Error as e: return e.sqlstate
S=["drop table if exists ntx","create table ntx (id int primary key, f float8)"]
R=__import__("random").Random(5)
T=["NaN"," nan ","+nan","-NaN","Infinity","-Infinity","inf","+inf","-inf","iNfInItY","infin","1e400","-1e400","1e-400","",".5","-.5","5.","+5.","5.e2",".e2",".","1_000","1..2","1e3","-0","0.0","0e999","1e","1e+3"," 12 ","1 2","1e308","2e308","1e-307","nan1"]
bad=0;n=0
def ck(q,p=None,bi=False):
    global bad,n
    n+=1; x,y=run(a,q,p,bi),run(b,q,p,bi)
    if x!=y: bad+=1; print(q,p,bi,"dovy",x,"pg",y)
for s in S: ck(s)
for i,t in enumerate(T):
    ck(f"select '{t}'::float8"); ck(f"insert into ntx values ({i},'{t}')")
    ck(f"select id from ntx where f='{t}' order by id"); ck(f"select id from ntx where f<'{t}' order by id")
for v in [float('nan'),float('inf'),float('-inf'),1.5,-0.0]:
    for bi in (False,True):
        ck("insert into ntx select max(id)+1, %s::float8 from ntx",(v,),bi); ck("select f from ntx where f=%s::float8 order by id",(v,),bi)
ck("select id,f from ntx order by f,id"); ck("select id,f from ntx order by f desc,id",None,True); ck("select f::text from ntx order by id")
for _ in range(3000):
    v=__import__("struct").unpack("d",R.randbytes(8))[0] if R.random()<.5 else round(R.uniform(-1,1),R.randint(1,17))*10**R.randint(-8,18)
    ck(f"select '{v!r}'::float8::text")
print(n,"statements",bad,"different")
