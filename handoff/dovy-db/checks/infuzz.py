# Random inserts, each a transaction of its own, on Dovy-DB and on PostgreSQL: tables with
# serial numbers, defaults, checks, generated columns, unique keys and indexes.
# infuzz.py DOVYPORT PGPORT SEED ROUNDS STATEMENTS
import sys,random,re,struct
from cl import C
D=C(int(sys.argv[1])); G=C(int(sys.argv[2])); R=random.Random(int(sys.argv[3])); bad=0; n=0; ref=0; codes={}
# A fraction into a whole number (rounded by PostgreSQL, refused by Dovy-DB) is left out.
def num(): return R.choice(["'x'","9223372036854775807","9223372036854775808","7 / 0"]) if R.random()<.01 else R.choice([str(R.randint(-50,400)) for _ in range(12)]+["null","2 + 3","-7","'12'","abs(-3)"])
def txt(): return R.choice(["'a'","'b'","'it''s'","''","null","'é'","'"+"z"*50+"'","lower('AB')","'%x'"%R.getrandbits(40),"'%x'"%R.getrandbits(40),"'%x'"%R.getrandbits(40),"'%d'"%R.randint(0,6000),"5"])
KIND={"id":num,"w":num,"c":txt,"v":txt,"k":num}
def code(r):
    m=re.search(r"ERR (\w+)",r); return m and m[1]
def ask(c,s): c.rows=[]; return c.q(s)
for rnd in range(int(sys.argv[4])):
    key=R.choice(["id bigserial primary key","id bigint primary key","id bigserial","id text primary key"]); T=f"create table tin ({key}, w bigint{R.choice([' not null','',' default 9'])}, c text{R.choice([' unique',''])}, v text{R.choice(['',chr(32)+'default '+chr(39)+'d'+chr(39)])}, k bigint{R.choice(['',' check (k < 380)'])}{R.choice([', g bigint generated always as (w + 1) stored',''])}{R.choice([', unique (w, v)',''])})"
    S=["drop table if exists tin",T]+[x for x in ["create index tw on tin (w)","create index tv on tin (v)"] if R.random()<.6]
    for s in S:
        a,b=ask(D,s),ask(G,s)
        if code(a) or code(b): print('SETUP',s,a,b)
    serial="serial" in key; log=S[:]
    for i in range(int(sys.argv[5])):
        cols=[c for c in KIND if not (c=="id" and serial) and R.random()<.8] or ["w"]
        if "text" in key: KIND["id"]=txt
        else: KIND["id"]=num
        rows=", ".join("("+", ".join(KIND[c]() for c in cols)+")" for _ in range(R.choice([1,1,1,2,5,20])))
        back=R.choice(["",""," returning w, c"," returning *"]) if not serial else R.choice([""," returning w, v"])
        s=f"insert into tin ({', '.join(cols)}) values {rows}{back}"; log.append(s); n+=1
        a,b=ask(D,s),ask(G,s); x,y=code(a),code(b)
        if x or y: ref+=1
        codes[(x,y)]=codes.get((x,y),0)+1
        w=("w, c, v, k" if serial else "*"); same=(x is not None)==(y is not None) and (x is not None or a==b)
        if same and i%10==9:
            for q in (f"select {w} from tin order by w, c, v, k"+("" if serial else ", id"),"select count(*) from tin where w = 5","select v, k from tin where v = 'd' order by k"):
                a,b=ask(D,q),ask(G,q); same=same and a==b
                if not same: log.append(q); break
        if not same:
            bad+=1; print("== round",rnd,"st",i,"|",log[-1][:400],"\n  dovy",a[:300],"\n  pg  ",b[:300],"\n ",T,flush=True); open(f"/tmp/dbf/inlog{sys.argv[3]}_{rnd}.sql","w").write(";\n".join(log)); break
print("rounds",rnd+1,"different",bad,"statements",n,"refused",ref,codes)
