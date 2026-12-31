"""ab.py REPO A B N OUT : the gate's Dovy programs built with compilers A and B, run in turns; ratio B/A of the best and the median time"""
import sys,os,re,subprocess,time,tomllib,statistics as st,math,shutil
repo,A,B,N,out=sys.argv[1:6]; N=int(N); only=set(sys.argv[6:])
m=tomllib.load(open(repo+'/bench/manifest.toml','rb')); w='/tmp/rs5/ab'; os.makedirs(w,exist_ok=True); res=[]
f=open(out,'a')
for b in m['bench']:
    n=b.get('name') or b['dir']
    if only and n not in only: continue
    d=repo+'/bench/'+b['dir']; ex=[]
    for t,c in (('a',A),('b',B)):
        s=f'{w}/{t}'; shutil.rmtree(s,ignore_errors=True); shutil.copytree(d,s)
        p=s+'/main.dovy'
        if not os.path.exists(p): break
        x=open(p).read(); x=re.sub(r'(const SIZE: Int = )[\d_]+',r'\g<1>'+str(b['size']),x); open(p,'w').write(x)
        e=f'{w}/{n.replace("/","_")}.{t}'; r=subprocess.run([c,'build','--release',p,'-o',e],capture_output=True,text=True,env=dict(os.environ,NO_COLOR='1'))
        if r.returncode: print(n,t,'BUILD',r.stderr[:300],flush=True); break
        ex.append(e)
    if len(ex)<2: continue
    T=([],[]); o=[None,None]
    for k in range(N+1):
        for i in ((0,1) if k%2 else (1,0)):
            s=time.perf_counter(); r=subprocess.run([ex[i]],capture_output=True); e=time.perf_counter()-s
            if r.returncode: print(n,i,'rc',r.returncode,r.stderr[:200])
            if k: T[i].append(e)
            else: o[i]=r.stdout
    a,c=min(T[0]),min(T[1]); ma,mc=st.median(T[0]),st.median(T[1]); res.append(c/a)
    l=f'{n:28s} A {a:.4f} B {c:.4f} best {c/a:.3f} median {mc/ma:.3f}{"" if c/a<1.05 else "  <<<"}'; print(l,flush=True); f.write(l+'\n'); f.flush()
    for e in ex: os.remove(e)
print('geomean best',round(math.exp(sum(map(math.log,res))/len(res)),4) if res else None)
