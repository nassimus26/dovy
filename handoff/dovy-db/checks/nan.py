import sys
from cl import C
c=C(int(sys.argv[1])); g=C(5544)
import struct,re
def nq(q):
    # Dovy-DB takes not-a-number as a binary parameter only.
    n=len(re.findall("'nan'",q,re.I))
    if not n: return c.q(q)
    i=[0]
    def sub(m): i[0]+=1; return "$%d"%i[0]
    t=re.sub("'nan'",sub,q,flags=re.I); v=struct.pack("!d",float("nan"))
    def f():
        b=b"\0\0"+struct.pack("!hh",1,1)+struct.pack("!h",n)+(struct.pack("!i",8)+v)*n
        c.k.sendall(c.m(b"P",b"\0"+t.encode()+b"\0"+struct.pack("!h",n)+struct.pack("!i",701)*n)+c.m(b"B",b+b"\0\0")+c.m(b"E",b"\0\0\0\0\0")+c.m(b"S",b"")); return c.till()
    return c.safe(f)
def norm(r): return ("ERR "+r.split("ERR ")[1][:5]) if "ERR" in r else r.replace("-NaN","NaN").replace("nan","NaN").replace("-0.0","0").replace("-0","0")
S="""create table b (id int primary key, f double precision unique, g double precision)
insert into b values (1,'NaN','-0'),(2,'-0','NaN'),(3,5,0),(4,null,1.5)
insert into b values (10,'NaN',1)
insert into b values (10,0,1)
insert into b values (10,'0',1) on conflict (f) do nothing
insert into b values (10,'nan',1) on conflict (f) do update set g = 7
select * from b order by id
select id from b order by f, id
select id from b order by f desc, id
select id from b order by f limit 2
select f, count(*) from b group by f order by f
select g, count(*) from b group by g order by g
select distinct g from b order by g
select a.id, b.id from b a join b on a.f = b.g order by a.id, b.id
select a.id, b.id from b a left join b on b.f = a.g order by a.id, b.id
select min(f), max(f), min(g), max(g) from b
select id from b where f = 'NaN'
select id from b where f <> 'NaN' order by id
select id from b where f > 1 order by id
select id from b where f >= 'NaN' order by id
select id from b where f < 'NaN' order by id
select id from b where f = 0
select id from b where f = '-0'
select id from b where f in ('NaN', 0) order by id
select id from b where f between 0 and 'NaN' order by id
select id from b where f between 6 and 'NaN' order by id
create table b1 (id int primary key, r double precision references b (f) on delete cascade on update cascade)
insert into b1 values (1, 0), (2, 'NaN'), (3, '-0')
insert into b1 values (4, 6)
update b set f = 9 where id = 2
select * from b1 order by id
delete from b where f = 'NaN'
select * from b1 order by id
update b set f = 'NaN' where id = 3
insert into b values (11, 'NaN', 1)
create index bg on b (g)
select id from b where g = 0 order by id
select id from b where g = 'NaN' order by id
select id from b where g >= 1 order by id
select id from b order by g, id""".split("\n")
for st in ([""," with (storage = columns)"] if len(sys.argv)<3 else [""]):
    n=0
    for t in ("b1","b"): c.q("drop table if exists "+t); g.q("drop table if exists "+t)
    for q in S:
        if st and ("unique" in q or "b1" in q or "values (1" in q and n>1 or "conflict" in q or "index" in q): q=q.replace(" unique","") if "unique" in q else None
        if not q: continue
        a=norm(nq(q+st if q.startswith("create table") else q)); b=norm(g.q(q)); n+=1
        if a!=b: print(st,q,"\n   dovy",a[:200],"\n   pg  ",b[:200])
    print("done",n)
