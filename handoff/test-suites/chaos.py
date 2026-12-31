"""chaos.py OUT PARALLEL SECONDS EXE[,EXE] MODE[,MODE] FIRSTSEED [SAMESEED]: chaos runs until SECONDS have passed; a line for each in OUT/runs.tsv; the log of a run that failed or hung is kept"""
import sys,os,subprocess,tempfile,time,threading,itertools
out,par,secs,exes,modes,first=sys.argv[1:7]; same=len(sys.argv)>7
os.makedirs(out,exist_ok=True); end=time.time()+int(secs); lk=threading.Lock(); f=open(out+'/runs.tsv','a')
M={'cut12':'--rounds 6 --writers 4 --appenders 12 --power-cut','churn':'--rounds 6 --writers 8','power':'--rounds 6 --writers 4 --appenders 6 --power-cut','mid':'--rounds 10 --writers 6 --appenders 4 --mid-op-crashes'}
def jobs():
    for s in itertools.count(int(first)):
        for m in modes.split(','):
            for e in exes.split(','): yield (int(first) if same else s),m,e,s
it=jobs()
def work():
    while time.time()<end:
        with lk: s,m,e,k=next(it)
        n=f'{os.path.basename(e)}-{m}-{s}-{k}'; t=time.time()
        with tempfile.TemporaryDirectory(prefix='chr',dir='/tmp',ignore_cleanup_errors=True) as d:
            try: r=subprocess.run([e,'chaos','--nodes','3','--max-nodes','5','--seed',str(s)]+M[m].split(),cwd=d,env=dict(os.environ,TMPDIR=d,NO_COLOR='1'),stdin=-3,capture_output=True,text=True,errors='replace',timeout=600); rc,o=r.returncode,r.stdout+r.stderr
            except subprocess.TimeoutExpired as x: rc,o='timeout',str((x.stdout or b'')[-20000:])+str((x.stderr or b'')[-20000:])
        busy='still busy' in o
        if rc or busy: open(f'{out}/{n}.log','w').write(o)
        with lk: f.write(f'{"ok" if rc==0 else "FAIL"}\t{time.time()-t:.0f}\t{"BUSY" if busy else "-"}\t{n}\t{rc}\n'); f.flush()
T=[threading.Thread(target=work) for _ in range(int(par))]
[t.start() for t in T]; [t.join() for t in T]
