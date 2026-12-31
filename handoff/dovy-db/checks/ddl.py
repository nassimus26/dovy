import threading,time,sys
from cl import C
a=C(5611)
print(a.q("drop table if exists w"),a.q("create table w (id int primary key, n int)"),a.q("insert into w values (1,0),(2,0),(3,0)"))
stop=False; nd=[0]
def ddl():
    d=C(5612)
    while not stop:
        d.q("create table zz (id int)"); d.q("drop table zz"); nd[0]+=2; time.sleep(float(sys.argv[1]))
t=threading.Thread(target=ddl); t.start()
r={"auto":[0,0],"block":[0,0]}; T=time.time(); c=C(5613); lat=[]
while time.time()-T<8:
    s=time.time(); x=c.q("update w set n = n + 1 where id = 1"); r["auto"][0]+=1; r["auto"][1]+="40001" in x; lat.append(time.time()-s)
    y="".join(c.q(q) for q in ["begin","select n from w where id = 2","update w set n = n + 1 where id = 2","select n from w where id = 3","commit"]); r["block"][0]+=1; r["block"][1]+="40001" in y
    if "40001" in y: c.q("rollback")
stop=True; t.join(); lat.sort(); print(r,"ddl",nd[0],"median ms",round(lat[len(lat)//2]*1e3,1),"p99",round(lat[int(len(lat)*.99)]*1e3,1))
