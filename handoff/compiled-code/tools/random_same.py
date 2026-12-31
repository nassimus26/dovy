import sys,subprocess,os,tempfile
from concurrent.futures import ThreadPoolExecutor
OLD,D=sys.argv[1:3]; ps=sys.argv[3:]
def r(*a):
    p=subprocess.run(a,capture_output=True); return p.returncode,p.stdout
def one(p):
    a=r(OLD,'run',p); b=r(D,'run',p)
    x=p[:-5]+'.rel'; c=r(D,'build','--release',p,'-o',x); c=r(x); 
    for q in (x,x+'.sbom.json'):
        if os.path.exists(q): os.remove(q)
    return p if a!=b or a!=c else None
with ThreadPoolExecutor(4) as e: bad=[x for x in e.map(one,ps) if x]
print(len(ps),'programs, wrong:',bad)
