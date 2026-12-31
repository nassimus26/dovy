"""dp.py WT DYDIR OUT PARALLEL [release|third] [NAMES...] : every conformance program built by dovyc (DYDIR/dovyc, DYDIR/rt/.dovy-build) and run as specified, with the leak check. Resumable: OUT/dp.tsv"""
import sys,os,subprocess,tempfile,threading,time,queue
W,Y,O,P,mode=sys.argv[1:6]; only=set(sys.argv[6:]); R=W+'/tests/conformance/run'; os.makedirs(O,exist_ok=True); T=O+'/dp.tsv'
done={l.split('\t')[1] for l in open(T) if l.startswith(('ok','skip'))} if os.path.exists(T) else set()
ns=sorted(f[:-5] for f in os.listdir(R) if f.endswith('.dovy')); q=queue.Queue(); lk=threading.Lock(); res=open(T,'a')
for i,n in enumerate(ns):
    if n not in done and (not only or n in only): q.put((i,n))
def rd(n,x,b=False):
    try: s=open(f'{R}/{n}.{x}','rb').read()
    except FileNotFoundError: return None
    return s if b else s.decode(errors='replace').replace('\r\n','\n')
def cut(s):
    if s is None or not s.startswith('warning: '): return s
    i=s.find('\nfailure:'); return '' if i<0 else s[i+1:]
def one(i,n):
    if any(l.startswith('import c ') or ' import c ' in l for l in open(f'{R}/{n}.dovy')) : return 'skip','imports C'
    rel=mode=='release' or mode=='third' and i%3==1
    with tempfile.TemporaryDirectory(prefix='one',dir='/tmp',ignore_cleanup_errors=True) as D:
        e=dict(os.environ,TMPDIR=D,NO_COLOR='1',DOVY_VERIFY_MIR='0')
        try: b=subprocess.run([Y+'/dovyc','build',n+'.dovy','-o',D+'/p','--std',W+'/std','--prelude',W+'/crates/dovy_hir/src','--runtime',Y+'/rt/.dovy-build']+(['--release'] if rel else []),cwd=R,env=e,capture_output=True,text=True,errors='replace',timeout=1200)
        except subprocess.TimeoutExpired: return 'FAIL','build timeout'
        if b.returncode: return ('skip','no runtime') if 'no libdovy_runtime' in b.stderr else ('FAIL',f'build {b.returncode} '+(b.stderr+b.stdout)[-600:])
        e.update(DOVY_PROFILE='dev',DOVY_CHECK_LEAKS='1',DOVY_SCRIPT_WORKER=W+'/target/release/dovy')
        try: r=subprocess.run([D+'/p']+(rd(n,'args') or '').splitlines(),cwd=R,env=e,input=rd(n,'in',True) or b'',capture_output=True,timeout=300)
        except subprocess.TimeoutExpired: return 'FAIL','run timeout'
        o,x=[s.decode(errors='replace').replace('\r\n','\n') for s in (r.stdout,r.stderr)]; st,fl=rd(n,'status'),cut(rd(n,'fail')); c=r.returncode; t='release ' if rel else 'dev '
        if st is not None:
            if c!=int(st) or x not in(rd(n,'stderr') or '',cut(rd(n,'stderr')) or ''): return 'FAIL',f'{t}status {c}, not {st.strip()}: {x[-500:]}'
        elif fl is not None: return ('ok',t) if c==70 and fl==x else ('FAIL',f'{t}status {c}, not the failure: {x[-500:]}')
        elif c: return 'FAIL',f'{t}status {c}: {x[-600:]}'
        if (rd(n,'out') or '')!=o: open(f'{O}/{n}.got','w').write(o); return 'FAIL',t+'output differs'
        if 'leak' in x and st is None: return 'FAIL',t+'leak: '+x[-500:]
        return 'ok',t
def work():
    while True:
        try: i,n=q.get_nowait()
        except queue.Empty: return
        a=time.time(); k,m=one(i,n)
        with lk: res.write(f'{k}\t{n}\t{time.time()-a:.0f}\t{m!r}\n'); res.flush()
ts=[threading.Thread(target=work) for _ in range(int(P))]; [t.start() for t in ts]; [t.join() for t in ts]; print('ENDDP')
