# killboth.py BIN1,BIN2,.. ROUNDS: servers of several versions take turns on one directory; acknowledged inserts in one step under hard stops: none lost, no half statement, no number twice
import sys,time,random,threading,subprocess,shutil,signal,os
src=open('/tmp/w/cluster_run.py').read().split("def clients(")[0]; exec(src)
BS=sys.argv[1].split(','); K=[0]; D='/var/tmp/kb'; shutil.rmtree(D,ignore_errors=True); PORT=5442; acked={}; stm=[0]; L=threading.Lock()
def start():
    B=BS[K[0]%len(BS)]; K[0]+=1
    p=subprocess.Popen([B,'--listen',f'127.0.0.1:{PORT}','--data',D,'--trust'],stdout=open('/tmp/w/kb.log','w'),stderr=subprocess.STDOUT)
    for _ in range(100):
        try: Pg(PORT); return p
        except Exception: time.sleep(.1)
    raise SystemExit("no start")
def psql(q): return subprocess.run(['psql','-h','127.0.0.1','-p',str(PORT),'-U','postgres','-qAtc',q],capture_output=True,text=True).stdout.split()
p=start(); psql("create table g (id bigserial primary key, st bigint, n int, code text unique)"); psql("create index g_st on g (st)"); psql("create table u (k text primary key, n bigint)"); psql("insert into u select 'k'||i, 0 from generate_series(0,99) g(i)") or [psql(f"insert into u values ('k{i}', 0)") for i in range(100)]
def run(stop):
    try: c=Pg(PORT)
    except Exception: return
    while not stop[0]:
        with L: stm[0]+=1; s=stm[0]
        n=random.choice([1,1,1,2,7,60])
        try: _,e=c.query(f"insert into g (st, n, code) values "+",".join(f"({s}, {n}, 'c{s}-{i}')" for i in range(n)))
        except Exception: return
        if e: print("error",e); return
        acked[s]=n
for r in range(int(sys.argv[2])):
    stop=[0]; ts=[threading.Thread(target=run,args=(stop,)) for _ in range(12)]; [t.start() for t in ts]
    time.sleep(1.2+random.random()); p.send_signal(signal.SIGKILL if r%3 else signal.SIGTERM); p.wait(); stop[0]=1; [t.join() for t in ts]
    p=start(); have={}
    for x in psql("select st, n, count(*) from g group by st, n"): a,b,c=map(int,x.split('|')); have[a]=(b,c)
    half=[s for s,(n,c) in have.items() if n!=c]; lost=[s for s in acked if s not in have]
    a,b=psql("select count(*), count(id) from g")[0].split('|'); by=sum(int(psql(f"select count(*) from g where st = {s}")[0])!=n for s,n in random.sample(sorted(acked.items()),40))
    top=int(psql("select max(id) from g")[0]); nx=int(psql("insert into g (st, n) values (0, 1) returning id")[0]); psql("delete from g where st = 0")
    print("round",r,"acked",len(acked),"rows",a,"lost",len(lost),"half",len(half),"index wrong",by,"next above",nx>top,flush=True)
p.kill()
