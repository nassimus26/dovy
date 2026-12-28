#!/usr/bin/env python3
# rebuilds.py SEED COUNT: the programs and the small edits of edits.py, built
# again in the same directory after each edit, and built from nothing in
# another: both must be refused, or do the same when run. What a proof takes
# out of a function rests on the functions around it, which an edit changes.
# Settings: DOVY, WORK, EDITS (per program), RELEASE=1.
import random,sys,subprocess,os,re,shutil
sys.dont_write_bytecode=True; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import edits as E
DOVY=os.path.abspath(E.DOVY); W=os.environ.get('WORK','/tmp/rebuilds'); os.makedirs(W,exist_ok=True); REL=['--release'] if os.environ.get('RELEASE') else []
def sh(c,d,t=100):
    try: p=subprocess.run(c,capture_output=True,text=True,env=dict(os.environ,DOVY_VERIFY_MIR='0'),cwd=d,timeout=t,errors='replace'); return p.returncode,p.stdout,p.stderr
    except subprocess.TimeoutExpired: return 'timeout','',''
def program(r):
    t=E.program(r); i=t.index('fun main()')
    return t[:i]+'fun attempt(f: () -> Unit) {\n    print(catchFailure(f).err()?.message ?? "fine")\n}\nfun main() {\n    for x in [0, 1, 2, 5, 9, -3] {\n'+''.join(f'        attempt {{ u{k}(x) }}\n' for k in range(6))+'    }\n}\n'
def put(d,t):
    os.makedirs(d+'/src',exist_ok=True)
    if not os.path.exists(d+'/dovy.toml'): open(d+'/dovy.toml','w').write('[package]\nname = "p"\nversion = "0.1.0"\n')
    open(d+'/src/main.dovy','w').write(t)
def go(seed):
    r=random.Random(seed); d=f'{W}/b{seed}'; c=f'{W}/c{seed}'; shutil.rmtree(d,ignore_errors=True); t=program(r); gone=[]; ran=0
    for k in range(int(os.environ.get('EDITS','25'))+1):
        if k: t=E.edit(r,t,gone)
        # A program that is refused is not run: its refused lines go.
        for _ in range(12):
            put(d,t); a=sh([DOVY,'build',*REL,'-o','../b.out'],d)
            if a[0]==0: break
            L=t.split('\n'); hit={int(m)-1 for m in re.findall(r'error: [^\n]*\n\s*--> [^\n]*:(\d+):\d+',a[2])}; ok=False
            for l in hit:
                if re.match(r'\s+(print|return|let q|require)',L[l]) and '{' not in L[l]:
                    L[l]=re.sub(r'(print\(|return |let q = ).*',lambda m:{'print(':'print(0)','return ':'return 1','let q = ':'let q = b'}[m[1]],L[l]) if 'require' not in L[l] else ''; ok=True
            if not ok: break
            t='\n'.join(L)
        if a[0]!=0: t=program(random.Random(f'{seed}/{k}')); gone=[]; continue
        x=sh(['../b.out'],d); shutil.rmtree(c,ignore_errors=True); put(c,t); b=sh([DOVY,'build',*REL,'-o','../c.out'],c); y=sh(['../c.out'],c); ran+=1
        if b[0]!=0 or x[:2]!=y[:2]:
            return (k,b[0],x[0],y[0],[(p,q) for p,q in zip(x[1].split('\n'),y[1].split('\n')) if p!=q][:3])
    shutil.rmtree(d); shutil.rmtree(c,ignore_errors=True); return ran
if __name__=='__main__':
    a,n=int(sys.argv[1]),int(sys.argv[2]); ok=k=0
    for s in range(a,a+n):
        b=go(s)
        if isinstance(b,int): ok+=1; k+=b
        else: print('SEED',s,b,flush=True)
    print('ok',ok,'of',n,'builds compared',k)
