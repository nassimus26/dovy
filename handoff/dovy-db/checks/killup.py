# killup.py BIN ROUNDS: acknowledged upserts of many rows and updates of a busy row under hard stops: none lost, no half statement, entries of the index equal the rows
import sys,time,random,threading,subprocess,shutil,signal
src=open('/tmp/w/cluster_run.py').read().split("def clients(")[0]; exec(src)
class Q(Pg):
    def query(self,s):
        r,e=Pg.query(self,s)
        if e: raise RuntimeError(e)
        return r
B=sys.argv[1]; D='/var/tmp/ku'; shutil.rmtree(D,ignore_errors=True); PORT=5444; L=threading.Lock()
C=6; B0=40; W=50   # C clients, each with its own blocks of W rows; all share the busy row
acked={}; sent={}; hits=[0]; tries=[0]; ver=[0]
def start():
    p=subprocess.Popen([B,'--listen',f'127.0.0.1:{PORT}','--data',D,'--trust'],stdout=open('/tmp/ku.log','w'),stderr=subprocess.STDOUT)
    for _ in range(100):
        try: Pg(PORT); return p
        except Exception: time.sleep(.1)
    raise SystemExit("no start")
def psql(q):
    r=subprocess.run(['psql','-h','127.0.0.1','-p',str(PORT),'-U','postgres','-qAtc',q],capture_output=True,text=True)
    if r.stderr: raise SystemExit(q[:80]+" : "+r.stderr)
    return r.stdout.split()
p=start(); psql("create table s (id bigint primary key, n bigint, v text)"); psql("create table x (id bigint primary key, n bigint, v text)"); psql("create index x_n on x (n)"); psql("create table h (id bigint primary key, n bigint)"); psql("insert into h values (1, 0)")
def run(i,stop):
    R=random.Random(i*1000+ver[0])
    try: g=Q(PORT)
    except Exception: return
    while not stop[0]:
        k=R.random()
        try:
            if k<0.5:
                with L: tries[0]+=1
                g.query("update h set n = n + 1 where id = 1")
                with L: hits[0]+=1
            else:
                t='s' if k<0.75 else 'x'; b=i*B0+R.randrange(B0)
                with L: ver[0]+=1; n=ver[0]; sent.setdefault((t,b),[]).append(n)
                r=','.join(f"({b*W+j}, {n}, 'v{n}')" if R.random()<.5 else f"({b}*{W}+{j}, {n}, 'v{n}')" for j in range(W))
                g.query(f"insert into {t} values {r} on conflict (id) do update set n = excluded.n, v = excluded.v")
                with L: acked[(t,b)]=n
        except Exception: return
lost=half=wrong=0
for rnd in range(int(sys.argv[2])):
    stop=[False]; ts=[threading.Thread(target=run,args=(i,stop)) for i in range(C)]
    for t in ts: t.start()
    time.sleep(1+random.random()*2); p.send_signal(signal.SIGKILL); p.wait(); stop[0]=True
    for t in ts: t.join()
    p=start(); h=int(psql("select n from h where id = 1")[0])
    if not hits[0]<=h<=tries[0]: lost+=1; print("busy row",h,"acked",hits[0],"sent",tries[0])
    hits[0]=tries[0]=h
    for t in 'sx':
        got={}
        for l in psql(f"select id, n, v from {t}"):
            a,n,v=l.split('|'); got.setdefault(int(a)//W,[]).append((int(n),v))
        for (tt,b),ns in sent.items():
            if tt!=t: continue
            r=got.get(b,[])
            if not r:
                if (t,b) in acked: lost+=1; print("lost block",t,b)
                continue
            if len(r)!=W or len(set(r))!=1 or r[0][1]!=f"v{r[0][0]}": half+=1; print("half",t,b,len(r),set(r)); continue
            n=r[0][0]
            if n not in ns or n<acked.get((t,b),0): lost+=1; print("old",t,b,n,acked.get((t,b)))
            acked[(t,b)]=n; ns[:]=[n]
    a=psql("select n, count(*) from x group by n order by n"); 
    for l in a[:40]:
        n,c=l.split('|')
        if psql(f"select count(*) from x where n = {n}")[0]!=c: wrong+=1; print("index",n,c)
    print("round",rnd,"busy",h,"statements",ver[0],"lost",lost,"half",half,"index wrong",wrong,flush=True)
p.kill(); shutil.rmtree(D,ignore_errors=True)
