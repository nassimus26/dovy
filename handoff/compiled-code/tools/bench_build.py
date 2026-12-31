import tomllib,re,os,subprocess,sys,json
from concurrent.futures import ThreadPoolExecutor
B=os.path.abspath(os.environ['BENCH'])+'/'; D=sys.argv[1]; tag=sys.argv[2]; only=sys.argv[3:]
m=[b for f in ('manifest.toml','whole.toml') for b in tomllib.load(open(B+f,'rb')).get('bench',[]) if b.get('compare',True) and 'dir' in b]
O=os.path.abspath(os.environ['OUT'])+'/'; sizes={}
def one(b):
    n=b['name']; d=B+b['dir']+'/'; size=b.get('compare_size',b['size'])
    if only and n not in only: return
    w=O+'src-'+n+'-'+tag; os.makedirs(w,exist_ok=True)
    for f in ('best.dovy','main.dovy'):
        if not os.path.exists(d+f): continue
        t=re.sub(r'const SIZE: Int = \d+','const SIZE: Int = %d'%size,open(d+f).read(),count=1); open(w+'/main.dovy','w').write(t)
        r=subprocess.run([D,'build','--release','--cpu','x86-64-v3',w+'/main.dovy','-o',w+'/main'],capture_output=True,text=True)
        if r.returncode==0: break
        print('fails',n,f,r.stderr[:100].replace('\n',' '))
    c=d+'best.c' if os.path.exists(d+'best.c') else d+'reference.c'
    if not os.path.exists(O+n+'.c') and os.path.exists(c): subprocess.run(['clang','-O3','-march=x86-64-v3',c,'-o',O+n+'.c','-lm','-lpthread']+b.get('libs',[]),capture_output=True)
with ThreadPoolExecutor(3) as e: list(e.map(one,m))
json.dump({b['name']:b.get('compare_size',b['size']) for b in m},open(O+'sizes.json','w'))
