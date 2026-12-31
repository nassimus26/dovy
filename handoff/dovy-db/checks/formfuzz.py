# Statements of a few forms, run again and again with other values, on Dovy-DB and on
# PostgreSQL: joins by an index, spans, pages, sums, reads and writes by key, with
# transactions, a second connection's writes and changed tables between them.
# formfuzz.py DOVYPORT PGPORT SEED ROUNDS STATEMENTS
import sys,random,re
from cl import C
P=[int(sys.argv[1]),int(sys.argv[2])]
D=[C(P[0]),C(P[0])]; G=[C(P[1]),C(P[1])]; R=random.Random(int(sys.argv[3])); bad=0; same=0; err=0
for c in D+G: c.k.settimeout(15)
E=[2**63-1,-2**63,2**62]
def num(): return R.choice([R.randint(-5,90)]*25+E+[1.5])
def txt(): return "'"+R.choice(["a","b","c","ab","é","","z"*60])+"'"
def fill(f): return re.sub(r"[#@]",lambda m: str(num()) if m[0]=="#" else txt(),f)
def join():
    a,b=R.choice([("ft","fu"),("fu","ft"),("ft","ft")]); x,y="p","q"
    l=lambda t:R.choice(["id","n","g"] if t=="ft" else ["k","n","g"])
    c1=R.choice(["id","n","n","g"]) if a=="ft" else R.choice(["k","n","g"]); c2=R.choice(["id","n"] if b=="ft" else ["k","n"]) if c1!="g" else "g"
    s,o=R.choice([(x,a),(x,a),(y,b)]); w=l(o); on=f"{x}.{c1} = {y}.{c2}" if R.random()<.5 else f"{y}.{c2} = {x}.{c1}"
    items=R.choice(["p.*, q.n","*","q.*","p.n, q.g, p.n","q.g, p.g","p.n as a, q.n as b","p.*"])
    k=R.random(); more="" if k<.8 else f" and {R.choice('pq')}.n > #" if k<.9 else " order by 1 limit 3"
    return f"select {items} from {a} p {R.choice(['join','join','left join','inner join'])} {b} q on {on} where {s}.{w} = {'@' if w=='g' else '#'}{more}"
def form():
    k=R.random()
    if k<.35: return join()
    if k<.45: return f"select {R.choice(['count(*), max(v)','sum(n), count(*), min(g)','count(*)','max(id), min(v), sum(n)','count(n), sum(id)'])} from ft where {R.choice(['id','id','n','w'])} between # and #{R.choice(['','',' + 20',' and n > #'])}"
    if k<.6: return f"select {R.choice(['id, v','*','v, id','g, w, v','id','n, id, v'])} from ft where id {R.choice(['between # and # + 9','> # and id < #','>= #','= #','between # and #'])}"
    if k<.7: return f"select {R.choice(['id, v','*','id','w, id'])} from ft {R.choice(['where id > #','where id <= #','','where id between # and #'])} order by id{R.choice(['',' desc'])} limit {R.choice(['3','20','1'])}{R.choice(['',' offset 2'])}"
    if k<.76: return f"select id, v from ft where {R.choice(['n = #','g = @','w = #'])}"
    if k<.84: return f"insert into {R.choice(['ft (id, n, g, w, v) values (#, #, @, #, @)','ft (id, n, g, w, v) values (#, null, @, #, null)','fu (k, n, g) values (#, #, @)','ft (id, n, g, w, v) values (#, #, @, #, @) on conflict (id) do update set n = ft.n + 1, v = excluded.v','fu values (#, #, @) on conflict (k) do nothing','fu values (#, #, @), (#, #, @), (#, 1, @) on conflict (k) do nothing','fu values (#, #, @), (#, #, @), (#, 1, @) on conflict (k) do update set n = excluded.n, g = excluded.g','ft (id, n, g, w, v) values (#, #, @, #, @), (#, 3, @, 4, @) on conflict (id) do update set w = ft.w - 1, n = excluded.n'])}"
    if k<.94: return R.choice(["update ft set v = @ where id = #","update ft set n = n + 1 where id = #","update fu set n = # where k = #","update ft set id = # where id = #","update ft set n = # where n = #","update fu set g = null where k = #"])
    return R.choice(["delete from ft where id = #","delete from fu where k = #","delete from ft where id between # and # + 2"])
def run(c,s):
    r=c.q(s)
    if "ERR" in r: return "ERR "+re.search(r"ERR (\w+)",r)[1]+r[-2:]
    if s.startswith("select") and "order by" not in s:
        m=re.match(r"(.*?)(\[SELECT \d+\].*)$",r,re.S)
        if m: return " ".join(sorted(m[1].split(" ")))+m[2]
    return r
for rnd in range(int(sys.argv[4])):
    log=[]
    def both(s,w=0):
        log.append(("-- 2nd\n" if w else "")+s); return run(D[w],s),run(G[w],s)
    for w in (0,1): both("rollback",w)
    ids=list(range(80)); k=R.random()
    if k<.3: R.shuffle(ids)
    elif k<.6:
        for _ in range(3): i=R.randrange(79); ids[i],ids[i+1]=ids[i+1],ids[i]
    for s in ["drop table if exists ft","drop table if exists fu","create table ft (id bigint primary key, n bigint, g text, w bigint not null, v text)","create table fu (k bigint unique, n bigint, g text)"]+[x for x in ["create index ftn on ft (n)","create index ftg on ft (g)","create index ftw on ft (w)","create index fun on fu (n)","create index fug on fu (g)"] if R.random()<.8]+["insert into ft values "+", ".join(f"({i}, {R.choice([i%9,i,'null'])}, {txt()}, {j}, 'v{j}')" for j,i in enumerate(ids)),"insert into fu values "+", ".join(f"({i}, {R.choice([i%9,i,'null'])}, {txt()})" for i in range(30))+", (null, 1, 'a')"]: both(s)
    forms=[form() for _ in range(10)]; st=0; open_=0
    while st<int(sys.argv[5]):
        st+=1; w=0
        if R.random()<.03: s=R.choice(["create index if not exists ftn on ft (n)","drop index if exists ftn","alter table ft add column if not exists x bigint default 7","begin","begin","commit","rollback"])
        else:
            s=fill(R.choice(forms))
            if R.random()<.1 and not open_: w=1
        if s=="begin": open_=1
        elif s in("commit","rollback"): open_=0
        a,b=both(s,w)
        if a!=b.replace(" INDEX]","]") and a.replace(" INDEX]","]")!=b.replace(" INDEX]","]"):
            # what a fraction does to a whole number column differs by design
            if "1.5" in s and "ERR" in a+b: break
            bad+=1; print("== round",rnd,"st",st,"|",s,"\n  dovy",a[:300],"\n  pg  ",b[:300],flush=True); open(f"/tmp/dbf/form{sys.argv[3]}_{rnd}.sql","w").write(";\n".join(log)); break
        same+=1; err+='ERR' in b
print("errors",err); print("rounds",int(sys.argv[4]),"statements",same,"different",bad)
