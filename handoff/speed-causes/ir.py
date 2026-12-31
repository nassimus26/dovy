# ir.py "ABLS" [names]: instructions executed (callgrind) per program and variant, relative to base
import subprocess,sys,os,re,concurrent.futures as cf
L=[l.split() for l in open(os.environ.get('LIST','small.txt'))]
names=[l for l in L if not sys.argv[2:] or l[0] in sys.argv[2:]]
abls=['base']+sys.argv[1].split()
def count(cmd):
    r=subprocess.run(['valgrind','--tool=callgrind','--callgrind-out-file=/dev/null']+cmd,capture_output=True,text=True)
    m=re.search(r'Collected : (\d+)',r.stderr)
    return (int(m.group(1)) if m else None), r.stdout
def job(x):
    l,a=x; n=l[0]
    if a=='C': return x,count([f'outs/{n}/c',l[2]])
    if not os.path.exists(f'outs/{n}/dovy-{a}'): subprocess.run(['./abs.sh']+l+[a],capture_output=True)
    if not os.path.exists(f'outs/{n}/dovy-{a}'): return x,(None,None)
    return x,count([f'outs/{n}/dovy-{a}'])
jobs=[(l,a) for l in names for a in abls]+[(l,'C') for l in names]
with cf.ThreadPoolExecutor(4) as ex: res={(l[0],a):v for (l,a),v in ex.map(job,jobs)}
print('%-13s %8s %8s '%('','C/dovy','dovy Mi')+' '.join('%9s'%a[:9] for a in abls[1:]))
for l in names:
    n=l[0]; b,o=res[(n,'base')]; c=res[(n,'C')][0]
    if not b or not c: print(n,'base or C failed'); continue
    row=[]
    for a in abls[1:]:
        v,oo=res[(n,a)]
        row.append('      n/a' if v is None else ('      BAD' if oo!=o else '%8.1f%%'%(100*(v/b-1))))
    print('%-13s %8.2f %8.0f '%(n,c/b,b/1e6)+' '.join(row),flush=True)
