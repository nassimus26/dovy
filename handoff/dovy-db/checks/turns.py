# turns.py OLD NEW PORT SEED TURNS : two versions of dovy-db take turns on one folder. After each
# turn of random statements the server is killed (-9) or stopped (TERM); the other one must read the same.
import sys,random,subprocess,time,shutil,os,signal,socket
from cl import C
old,new,P,seed,T=sys.argv[1],sys.argv[2],int(sys.argv[3]),int(sys.argv[4]),int(sys.argv[5])
R=random.Random(seed); D=f"/tmp/dbf/turns{P}"; shutil.rmtree(D,ignore_errors=True)
def up(b):
    p=subprocess.Popen([b,"--data",D,"--listen",f"127.0.0.1:{P}","--trust"],stdin=subprocess.DEVNULL,stdout=open(D+".log","a"),stderr=subprocess.STDOUT)
    for _ in range(200):
        try: socket.create_connection(("127.0.0.1",P),1).close(); break
        except OSError: time.sleep(.05)
        if p.poll() is not None: print("DIED",b,open(D+".log").read()[-500:]); sys.exit(1)
    c=C(P); c.k.settimeout(60); return p,c
def ok(r):
    if "ERR" in r or "WAITS" in r or "CLOSED" in r:
        errs[r.split("ERR")[-1][:60]]=errs.get(r.split("ERR")[-1][:60],0)+1; return False
    return True
errs={}
types={"n":"int","b":"bigint","f":"double precision","s":"text","d":"numeric","t":"timestamptz","o":"boolean","r":"real","sm":"smallint","dt":"date"}
def lit(t):
    if R.random()<.15: return "null"
    n=R.randint(-10**R.randint(1,9),10**R.randint(1,9))
    return {"int":f"{n}","bigint":f"{n*9223}","double precision":f"{n/7}","text":"'"+R.choice(["","é","a'' b","x"*R.randint(0,30),"日本",f"k{n%50}"])+R.choice(["","","long "*R.randint(1,400)])+"'","numeric":f"{n/100:.4f}",
      "timestamptz":f"'20{R.randint(10,30)}-0{R.randint(1,9)}-1{R.randint(0,9)} 0{R.randint(0,9)}:00:00.{R.randint(0,999999):06d}+00'","uuid":"'"+"%032x'"%R.getrandbits(128),"jsonb":"'{\"a\": %d, \"b\": [1, \"%s\"]}'"%(n,"z"*R.randint(0,40)),
      "boolean":R.choice(["true","false"]),"bytea":"'\\x%s'"%("%x"%R.getrandbits(64)).rjust(16,"0"),"real":f"{n/3}","smallint":f"{n%3000}","date":f"'2026-0{R.randint(1,9)}-1{R.randint(0,9)}'"}[t]
tabs={}; nt=0
def mk(c):
    global nt
    nt+=1; k=R.choice(["n","b","s"]); cs=R.sample([x for x in types if x!=k],R.randint(2,9))
    key={"n":"int","b":"bigint","s":"text","u":"uuid"}[k]
    if ok(c.q(f"create table t{nt} (id {key} primary key, "+", ".join(f"{x} {types[x]}" for x in cs)+")")): tabs[f"t{nt}"]=(key,cs)
def step(c):
    x=R.random()
    if len(tabs)<3 or x<.01: return mk(c)
    t=R.choice(list(tabs)); key,cs=tabs[t]
    def kv(): 
        n=R.choice([R.randint(0,400),R.randint(0,400),R.randint(-2**31,2**31-1)])
        return {"int":f"{n}","bigint":f"{n*(1 if abs(n)<500 else 7**9)}","text":f"'k{n}'","uuid":"'%032x'"%(abs(n)*7919)}[key]
    if x<.45:
        ks={kv() for _ in range(R.choice([1,1,3,40,300]))}
        ok(c.q(f"insert into {t} values "+", ".join("("+", ".join([k]+[lit(types[y]) for y in cs])+")" for k in ks)+" on conflict (id) do update set "+", ".join(f"{y} = excluded.{y}" for y in R.sample(cs,1))))
    elif x<.7: y=R.choice(cs); ok(c.q(f"update {t} set {y} = {lit(types[y])} where id "+R.choice(["=","=",">"])+f" {kv()}"))
    elif x<.85: ok(c.q(f"delete from {t} where id "+R.choice(["=","=","="," <"])+f" {kv()}"))
    elif x<.88:
        y=R.choice(cs)
        if types[y] not in("jsonb","bytea"): ok(c.q(f"create index i{R.randint(0,10**9)} on {t} ({y})"))
    elif x<.9:
        z=[y for y in types if y not in cs]
        if z and ok(c.q(f"alter table {t} add column {z[0]} {types[z[0]]}")): cs.append(z[0])
    elif x<.91 and len(cs)>2:
        y=R.choice(cs)
        if ok(c.q(f"alter table {t} drop column {y}")): cs.remove(y)
    elif x<.92: 
        if ok(c.q(f"drop table {t}")): del tabs[t]
    else:
        c.q("begin")
        for _ in range(R.randint(1,5)):
            c.q(f"insert into {t} values ("+", ".join([kv()]+[lit(types[y]) for y in cs])+") on conflict (id) do nothing")
        c.q(R.choice(["commit","commit","rollback"]))
def dump(c):
    out={}
    for t,(key,cs) in sorted(tabs.items()):
        out[t]=c.q(f"select * from {t} order by id"); out[t+"#"]=c.q(f"select count(*) from {t}")
        for y in cs:
            if types[y] in("int","bigint","text","date"): out[t+y]=c.q(f"select id from {t} where {y} >= {lit(types[y]).replace('null','NULL') if False else {'int':'0','bigint':'0','text':chr(39)+'k'+chr(39),'date':chr(39)+'2026-05-01'+chr(39)}[types[y]]} order by {y}, id")
    return out
p,c=up(old); n=0
for turn in range(T):
    for _ in range(R.randint(20,250)): step(c); n+=1
    if R.random()<.3: c.q("checkpoint")
    a=dump(c); how=R.choice([signal.SIGKILL,signal.SIGKILL,signal.SIGTERM]); p.send_signal(how); p.wait()
    b=new if turn%2==0 else old
    p,c=up(b); d=dump(c)
    bad=[k for k in a if a[k]!=d[k]]
    if bad: print("DIFFERS turn",turn,how,b,bad[:4],[ (a[k][:200],d[k][:200]) for k in bad[:1]]); break
else: print("seed",seed,"ok turns",T,"statements",n,"tables",len(tabs),"rows",sum(int(c.q(f"select count(*) from {t}").split()[0]) for t in tabs),"errors",sorted(errs.items(),key=lambda x:-x[1])[:6])
p.kill(); p.wait(); shutil.rmtree(D,ignore_errors=True)
