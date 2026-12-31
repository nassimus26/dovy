import sys,os,re,subprocess,tempfile
from concurrent.futures import ThreadPoolExecutor
D,S=sys.argv[1:3]; ps=sys.argv[3:]; R=os.environ.get('DOVY_TREE',os.getcwd())
if ps==['conf']: ps=sorted('tests/conformance/run/'+f for f in os.listdir(R+'/tests/conformance/run') if f.endswith('.dovy'))
E_=dict(os.environ,DOVY_MIR_RAW='1')
G=re.compile(r'\d+(drop|trace|retain|close|eq|hash)\$\$\d+\$\$')
def h(m):
    try: t=bytes.fromhex(m[1]).decode()
    except Exception: return m[0]
    return 'x'+G.sub(r'\1$$',t)
def norm(b): return [re.sub(r'\bx([0-9a-f]{8,})\b',h,l) for l in b.decode(errors='replace').split('\n') if not l.startswith('file ')]
def run(a): return subprocess.run(a,capture_output=True,env=E_,cwd=R)
def one(p):
    n=os.path.basename(p)[:-5]
    if n=='main': n=os.path.basename(os.path.dirname(p)) and 'main'
    a=run([D,'mir-text',p])
    if a.returncode: return 'skip '+p
    with tempfile.TemporaryDirectory() as d:
        u=d+'/u'
        if run([D,'unit',p,u]).returncode==0: b=run([S,'unit-mir-lower','crates/dovy_hir/src',u,n])
        else: b=run([S,'mir-lower','crates/dovy_hir/src',p,n])
    x,y=norm(a.stdout),norm(b.stdout); 
    k=sum(l.startswith('fn ') and '__setAlone' in l for l in x)
    if x==y: return 'same %d %s'%(k,p)
    diff=[(l,m) for l,m in zip(x,y) if l!=m]
    return 'DIFF %d %s %d lines %d/%d %s'%(k,p,len(diff),len(x),len(y),(str(diff[0])[:300] if diff else ''))+b.stderr.decode()[-200:]
with ThreadPoolExecutor(4) as e:
    out=list(e.map(one,ps))
from collections import Counter
print(Counter(o.split()[0] for o in out), 'with alone', sum(int(o.split()[1])>0 for o in out if o[0]!='s' or o[1]=='a'))
print('\n'.join(o for o in out if o.startswith('DIFF')) or 'no differences'); None
