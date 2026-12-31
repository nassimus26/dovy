import psycopg
a=psycopg.connect("host=127.0.0.1 port=5601 user=dovy dbname=dovy",autocommit=True)
b=psycopg.connect("host=localhost port=5544 user=postgres dbname=two",autocommit=True)
def run(c,q):
    try:
        r=c.execute(q); return [tuple(map(str,x)) for x in r.fetchall()] if r.description else r.statusmessage.split()[0]
    except psycopg.Error as e: return e.sqlstate
Q=["drop table if exists e0,e1","create table e0 (id int primary key, f float8, t text)","create table e1 (id int primary key, g int)"]
W=["nosuch = 1","id = 1 and nosuch = 1","nosuch(id)","id = 1 or nosuch(id) = 2","e0.nosuch = 1","upper(nosuch) = 'x'","id in (1, nosuch)","id between 1 and nosuch","case when nosuch then true else false end","lower(t) = 'a'","f < .5","f > 1.e2","f = 1e400","id = 1_0","coalesce(f, 1.5) > 1","nosuch is null","not nosuch","t like nosuch","now() is not null","length(t) = 1","current_date is not null","abs(id) = 1","t = current_user"]
for fill in range(2):
    if fill: Q+=["delete from e0","insert into e0 values (1,1,'a'),(2,2,'bb'),(3,null,'a')"]
    for w in W: Q+= [f"select id from e0 where {w}",f"update e0 set f = 1 where {w}",f"delete from e0 where {w} and id > 99",f"select e0.id from e0 join e1 on {w.replace(chr(105)+chr(100)+chr(32),'e0.id ')} "]
    for v in ["nosuch","nosuch(1)","f + nosuch","upper(nosuch)","1e400",".5","coalesce(nosuch, 1)","length(t)"]: Q+=[f"update e0 set f = {v}",f"update e0 set f = {v} where id = 77",f"select {v} from e0",f"select id from e0 order by {v}, id",f"select count(*) from e0 group by {v}"]
    Q+=["select f, count(*) from e0 group by 1","select f as k, count(*) from e0 group by k","select length(t) id, count(*) from e0 group by id order by 1","select 1 as k, count(*) from e0 group by k","select 5 as id","select id as k from e0 order by k","select id k from e0 group by k order by k","select f, count(*) c from e0 group by f order by c desc, f","select * from e0 order by 1","select upper(t) u from e0 order by u","update e0 set nosuch = 1","select id from e0 order by e0.nosuch","select e0.id from e0 left join e1 on e1.g = e0.nosuch","select e0.id from e0 left join e1 on e1.g = e0.id order by e1.g, e0.id","select sum(nosuch) from e0","select max(id) from e0 having nosuch = 1","select max(id) m from e0 having max(id) > 0","delete from e0 where id = 99 returning nosuch","insert into e0 values (1,1,'a') on conflict (id) do update set f = nosuch","insert into e0 values (2,2,'b') on conflict (id) do update set f = excluded.f + 1"]
bad=0
for q in Q:
    x,y=run(a,q),run(b,q)
    if x!=y: bad+=1; print(q,"| dovy",x,"| pg",y)
print(len(Q),bad)
