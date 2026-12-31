"""run.py WORKTREE OUTDIR [regex] : run every test of a release test build, 4 at a time, one log each."""
import tempfile,shutil,sys,re,os,subprocess,json,time,threading,queue
wt,out=sys.argv[1:3]; pat=re.compile(sys.argv[3]) if len(sys.argv)>3 else None
W=int(os.environ.get('W','4'))
os.makedirs(out,exist_ok=True)
head=subprocess.run(['git','rev-parse','HEAD'],cwd=wt,capture_output=True,text=True).stdout.strip()
if os.path.exists(out+'/commit'):
    if open(out+'/commit').read()!=head: sys.exit(out+' holds the results of another commit')
elif os.path.exists(out+'/results.tsv'): sys.exit(out+' holds results of an unknown commit')
open(out+'/commit','w').write(head)
base=dict(os.environ,DOVY_VERIFY_MIR=os.environ.get('VER','0'),DOVY_CONFORMANCE='required',NO_COLOR='1',DOVY_GPU_REQUIRED='vulkan,webgpu,clang,naga',
 PATH='/home/user/runner/bin:'+os.environ['PATH'],RUSTFLAGS='')
base.pop('RUSTFLAGS'); base['DOVY_RUNTIME_TARGETS']='wasm32-unknown-unknown,wasm32-wasip2'
r=subprocess.run(['cargo','test','--release','--workspace','--no-run','--message-format=json'],cwd=wt,capture_output=True,text=True,env=dict(base,RUSTFLAGS='-D warnings'))
bins=[]
for l in r.stdout.splitlines():
    m=json.loads(l) if l.startswith('{') else {}
    if m.get('executable') and m.get('profile',{}).get('test'):
        bins.append((m['target']['name'],m['target']['kind'][0],os.path.dirname(m['manifest_path']),m['executable']))
if not bins: sys.exit(r.stderr[-3000:])
jobs=[]
for n,k,d,e in bins:
    ls=subprocess.run([e,'--list','--format','terse'],cwd=d,capture_output=True,text=True,env=base).stdout
    ts=[x[:-6] for x in ls.splitlines() if x.endswith(': test')]
    if k!='test': jobs.append((f'{n}.unit.{k}',d,[e],{},5)); continue
    if n.startswith('selfhost') and n!='selfhost':
        jobs.append((n,d,[e,'--test-threads=2'],{},2)); continue
    for t in ts:
        if n=='conformance' and t.endswith('run_as_specified'):
            N={'p':8,'m':8,'r':24}[t[0]]; pr={'p':1,'m':3,'r':9}[t[0]]
            for i in range(N): jobs.append((f'{n}.{t}.{i}of{N}',d,[e,'--exact',t],{'DOVY_CONFORMANCE_SHARD':f'{i}/{N}'},pr))
        else: jobs.append((f'{n}.{t}',d,[e,'--exact',t],{},0 if n in('conformance','selfhost') else 2))
jobs=[j for j in jobs if not pat or pat.search(j[0])]
# What passed in this OUTDIR is not run again.
passed={l.split('\t')[2] for l in open(out+'/results.tsv') if l.startswith('ok')} if os.path.exists(out+'/results.tsv') else set()
jobs=[j for j in jobs if j[0] not in passed]
jobs.sort(key=lambda j:j[4])
q=queue.Queue(); [q.put(j) for j in jobs]
print(len(jobs),'jobs',flush=True); res=open(out+'/results.tsv','a'); lk=threading.Lock()
def avail():
    return int(re.search(r'MemAvailable:\s+(\d+)',open('/proc/meminfo').read())[1])/1e6
def work():
    while True:
        try: n,d,c,ev,_=q.get_nowait()
        except queue.Empty: return
        while avail()<3.5: time.sleep(5)
        t=time.time(); f=re.sub(r'[^\w.]','_',n)
        tmp=tempfile.mkdtemp(prefix='r',dir='/tmp')
        with open(f'{out}/{f}.log','w') as lf:
            p=subprocess.Popen(['unshare','-m','sh','-c','mkdir $0/u $0/w $0/t && mount -t overlay overlay -o lowerdir=$1,upperdir=$0/u,workdir=$0/w $1 && cd "$2" && shift 2 && exec "$@"',tmp,wt,d]+c+['--nocapture'],cwd=d,env=dict(base,CARGO_MANIFEST_DIR=d,TMPDIR=tmp+'/t',**ev),stdout=lf,stderr=lf,stdin=subprocess.DEVNULL,start_new_session=True)
            try: rc=p.wait(5400)
            except subprocess.TimeoutExpired:
                os.killpg(p.pid,9); rc='timeout'
        shutil.rmtree(tmp,ignore_errors=True)
        with lk: res.write(f'{"ok" if rc==0 else "FAIL"}\t{time.time()-t:.0f}\t{n}\t{rc}\n'); res.flush()
th=[threading.Thread(target=work) for _ in range(W)]
[x.start() for x in th]; [x.join() for x in th]; print('done')
