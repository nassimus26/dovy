# tear.py OLD NEW ROUNDS: the two versions in turns on one database; after each kill the newest log is cut inside its last records, as a write that a power cut stopped. Whole statements must come back up to some point, and nothing after it.
import sys,time,random,threading,subprocess,shutil,signal,os,glob
src=open('/tmp/w/cluster_run.py').read().split("def clients(")[0]; exec(src)
BS=sys.argv[1:3]; D='/var/tmp/tr'; shutil.rmtree(D,ignore_errors=True); PORT=5443
rnd=random.Random(int(sys.argv[4]) if len(sys.argv)>4 else 1)
def start(b):
    p=subprocess.Popen([b,'--listen',f'127.0.0.1:{PORT}','--data',D,'--trust'],stdout=open('/tmp/w/tr.log','a'),stderr=subprocess.STDOUT)
    for _ in range(100):
        try: Pg(PORT); return p
        except Exception: time.sleep(.1)
    raise SystemExit("no start of "+b)
def psql(q):
    r=subprocess.run(['psql','-h','127.0.0.1','-p',str(PORT),'-U','postgres','-qAtc',q],capture_output=True,text=True)
    if r.stderr: raise SystemExit(q[:80]+": "+r.stderr)
    return r.stdout.split()
p=start(BS[0]); psql("create table g (st bigint primary key, n int, v text)"); psql("create index g_n on g (n)"); psql("create table u (k text primary key, st bigint)")
st=0; floor=0
for r in range(int(sys.argv[3])):
    b=BS[r%2]; c=Pg(PORT); base=st
    for i in range(rnd.randint(30,300)):
        st+=1
        # each statement a step: st in g, and the same in u
        _,e=c.query(f"insert into g values ({st}, {st%7}, '{'x'*rnd.randint(1,900)}')"); assert not e,e
        _,e=c.query(f"insert into u values ('a', {st}) on conflict (k) do update set st = excluded.st"); assert not e,e
    p.send_signal(signal.SIGKILL); p.wait()
    logs=[f for f in glob.glob(D+'/**/*',recursive=True) if 'wal' in f or f.endswith('.log')]
    f=max(logs,key=os.path.getmtime); d=bytearray(open(f,'rb').read()); end=len(d.rstrip(b'\0')); size=len(d)
    how=rnd.choice(['none','zero','cut','garble']); n=rnd.randint(1,min(900,end//2)) if how!='none' else 0
    if how=='zero': d[end-n:end]=bytes(n)
    elif how=='cut': d=d[:end-n]
    elif how=='garble': d[end-n]^=0x55
    open(f,'wb').write(d)
    b=BS[(r+1)%2]; p=start(b)
    have=[int(x) for x in psql("select st from g order by st")]; u=int(psql("select st from u")[0]); n7=sum(int(psql(f"select count(*) from g where n = {k}")[0]) for k in range(7))
    top=have[-1]; ok=have==list(range(1,top+1)) and u in (top,top-1) and n7==len(have) and top>=base and (n or top==st)
    print("round",r,"opened by",os.path.basename(b),how,n,"file",size,"records",end,"rows to",top,"of",st,"OK" if ok else f"WRONG u {u} index {n7}",flush=True)
    if not ok: raise SystemExit(1)
    psql(f"delete from g where st > {top}"); st=top
p.kill()
