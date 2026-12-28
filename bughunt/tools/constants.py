#!/usr/bin/env python3
# constants.py SEED COUNT: the functions of edits.py, with contracts, called at
# run time and as the value of a `const`: both must give the same, and a call
# that fails when it runs must be refused as a constant (13.3, 32.6).
# Settings: DOVY, WORK.
import sys,re,random,subprocess,os
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode=True
import edits as E
DOVY=E.DOVY; W=os.environ.get('WORK','/tmp/constants'); os.makedirs(W,exist_ok=True)
def sh(c): p=subprocess.run(c,capture_output=True,text=True,timeout=100); return p.returncode,p.stdout,p.stderr
ok=n=0
for s in range(int(sys.argv[1]),int(sys.argv[1])+int(sys.argv[2])):
    r=random.Random(s); t=E.program(r).replace('print("t")','s0()').split('fun u0(')[0]+'fun s0() {}\n'
    A=[(i,a,b) for i in range(8) for a in (0,1,3,-2,8) for b in (0,2,5)]; f=f'{W}/c{s}.dovy'
    for _ in range(9):
        open(f,'w').write(t+'fun num(s: String): Int = s.toInt() ?? 0\nfun main() {\n'+''.join(f'    print("{i} {a} {b} ${{catchFailure<Int> {{ f{i}(num("{a}"), num("{b}")) }}.ok()}}")\n' for i,a,b in A if f'fun f{i}(' in t)+'}\n')
        c,x,e=sh([DOVY,'build',f,'-o',f[:-5]])
        if c==0: break
        L=t.split('\n'); h=[int(m)-1 for m in re.findall(r'error: [^\n]*\n\s*--> [^\n]*:(\d+):\d+',e)]
        for l in h: L[l]=re.sub(r'return .*','return 1',L[l]) if 'return' in L[l] and l<len(L) else L[l]
        if '\n'.join(L)==t: break
        t='\n'.join(L)
    if c: print('skip',s,e[:200]); continue
    R=[l.split() for l in sh([f[:-5]])[1].split('\n') if l]
    G=[q for q in R if q[3]!='null']; Bd=[q for q in R if q[3]=='null'][:3]
    open(f,'w').write(t+''.join(f'const K{k}: Int = f{q[0]}({q[1]}, {q[2]})\n' for k,q in enumerate(G))+'fun main() {\n'+''.join(f'    print(K{k})\n' for k in range(len(G)))+'}\n')
    c,x,e=sh([DOVY,'run',f]); n+=len(G)
    if c or x.split()!=[q[3] for q in G]: print('SEED',s,c,e[:400],[(q,y) for q,y in zip(G,x.split()) if q[3]!=y][:3]); continue
    for q in Bd:
        open(f,'w').write(t+f'const K: Int = f{q[0]}({q[1]}, {q[2]})\nfun main() {{\n    print(K)\n}}\n'); c,x,e=sh([DOVY,'run',f])
        if c==0: print('ACCEPTED',s,q,x)
    ok+=1
print('ok',ok,'values',n)
