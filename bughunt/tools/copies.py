#!/usr/bin/env python3
# copies.py SEED COUNT: random functions that change lists of 1,000 numbers in
# place, held under several names. All are marked `@NoCopy`; the marks that the
# compiler refuses are taken away, and each function that keeps its mark is run:
# COPIES is one that allocated a list more than the program made (33.1).
# Settings: DOVY, DOVYC (compared where it is set), RUNTIME, WORK.
import random,sys,subprocess,os,re
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOVY=os.environ.get('DOVY',R+'/target/release/dovy'); DOVYC=os.environ.get('DOVYC'); W=os.environ.get('WORK','/tmp/copies'); os.makedirs(W,exist_ok=True)
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src',DOVY_RUNTIME_DIR=os.environ.get('RUNTIME',''),DOVY_VERIFY_MIR='0')
def sh(c,t=200):
    try: p=subprocess.run(c,capture_output=True,text=True,env=env,timeout=t,errors='replace'); return p.returncode,p.stdout,p.stderr
    except subprocess.TimeoutExpired: return 'timeout','',''
N=24
HEAD='''import perf
import sync.{Atomic}
lazy let made: Atomic<Int> = Atomic(0)
class Box(pub var l: List<Int>, pub var rows: List<List<Int>> = [], pub var last: List<Int>? = null)
value Val(pub l: List<Int>, pub n: Int = 0) {
    pub mut fun put(k: Int) {
        l[k] = 9
    }
    pub fun sum(): Int = l[0] + n
}
fun make(): List<Int> {
    _ = made.update { it + 1 }
    var out: List<Int> = []
    out.reserve(1000)
    for i in 0..<1000 {
        out.add(i)
    }
    return out
}
fun dup(x: List<Int>): List<Int> {
    _ = made.update { it + 1 }
    return x.copy()
}
fun look(x: List<Int>): Int = x[3] + x.count
fun same(x: List<Int>): List<Int> = x
fun keep(o: Box, x: List<Int>) {
    o.l = x
}
fun apply(f: () -> Int): Int = f()
'''
def gen(seed):
    r=random.Random(seed); fs=[]
    for i in range(N):
        ls=['xs','v.l']; L=[]; k=[0]; vals=['v']
        def st(d):
            k[0]+=1; j=f't{k[0]}'; a=r.choice(ls); b=r.choice(ls); q=r.random()
            if q<.28 and d:
                kl,kv=len(ls),len(vals); body=sum([st(d-1) for _ in range(r.randint(1,3))],[]); del ls[kl:]; del vals[kv:]
                h=r.choice(['if a > 1 {','if %s.count > a {'%b,'for i%d in 0..<2 {'%k[0],'for q%d in %s.take(2) {'%(k[0],b),'while n < %d {'%r.randint(1,3)])
                if h.startswith('while'): body.append('n += 1')
                if r.random()<.2 and 'if' not in h: body.append(r.choice(['if n > 3 {','if a > 2 {'])); body+=['    '+r.choice(['break','continue'] if not h.startswith('while') else ['break']),'}']
                e=['} else {']+['    '+x for x in st(0)] if h.startswith('if') and r.random()<.4 else []
                del ls[kl:]; del vals[kv:]
                return [h]+['    '+x for x in body]+e+['}']
            def new(e): ls.append(j); return [f'var {j} = {e}']
            c=[lambda:[f'{a}[{r.randint(0,9)}] = {r.randint(0,9)}']]*7*2+[lambda:[f'{a}.swap(0, 1)'],lambda:[f'{a}[1] += 1'],lambda:new(b),*[lambda:new('make()')]*5,lambda:new(f'dup({b})'),lambda:new(f'same({b})'),lambda:[f'{a} = {b}'],lambda:[f'{a} = make()'],lambda:[f'{a} = dup({b})'],lambda:[f'n += look({b})'],lambda:[f'keep(o, {b})'],lambda:[f'n += o.l[0]'],
               lambda:[f'o.last = {b}'],lambda:[f'let {j} = {{ -> {b}[0] }}',f'n += {j}()'] if b=='xs' and 0 else [f'n += {b}[2]'],lambda:[f'{r.choice(vals)}.put(1)'],lambda:(vals.append(j),ls.append(j+'.l'),[f'var {j} = {r.choice(vals[:-1])}'])[2],lambda:(vals.append(j),ls.append(j+'.l'),[f'var {j} = Val({b})'])[2],lambda:[f'n += {r.choice(vals)}.sum()'],lambda:[f'for {j} in {b} {{',f'    {a}[0] = {j}','    if n >= 0 {','        break','    }','}'],
               lambda:[f'let {j} = [{b}]',f'n += {j}[0][1]'],lambda:[f'let ({j}, {j}b) = ({b}, 1)',f'n += {j}[{j}b]'],lambda:[f'match {b} {{','    [] -> {}',f'    {j} -> {{',f'        n += {j}[0]','    }','}'],lambda:[f'let {j} = {b}.first ?? 0',f'n += {j}'],lambda:[f'n += catchFailure<Int> {{ {b}[1] }}.ok() ?? 0'] if '.' not in b and b!='xs' and 0 else [f'n += {b}.count']]
            if fs: c+=[lambda:(lambda x,y:[f'n += e{r.randrange(len(fs))}(&{x}, &{y}, o, a)'])(*(lambda x,y:(x,y) if x!=y+'.l' else (('xs',y)))(a,r.choice(vals)))]*4
            return r.choice(c)()
        for _ in range(r.randint(2,5)): L+=st(2)
        fs.append(f'pub fun e{i}(xs: inout List<Int>, v: inout Val, o: Box, a: Int): Int {{\n    var n = 0\n    '+'\n    '.join(L)+'\n    return n\n}')
    return fs
def text(fs,mark):
    out=HEAD
    for i,f in enumerate(fs): out+=('@NoCopy\n' if i in mark else '')+f+'\n'
    for i in range(N): out+=f'fun w{i}(a: Int): Int {{\n    var x = make()\n    var v = Val(make())\n    let o = Box(make())\n    return e{i}(&x, &v, o, a)\n}}\n'
    out+='fun one(name: String, body: () -> Int) {\n    let ok = catchFailure<Unit> { _ = body() }.isOk()\n    if not ok {\n        return\n    }\n    let before = made.load()\n    let bytes = perf.costOf({ -> body() }).allocatedBytes\n    let extra = bytes - (made.load() - before) * unit()\n    if extra > 4000 {\n        print("COPIES $name $extra")\n    }\n}\nlazy let size: Int = perf.costOf({ -> make() }).allocatedBytes\nfun unit(): Int = size\nfun main() {\n    _ = made.load()\n    _ = unit()\n    for a in 0..3 {\n'+''.join(f'        one("e{i}", {{ -> w{i}(a) }})\n' for i in sorted(mark))+'    }\n}\n'
    return out
def go(seed):
    fs=gen(seed); f=f'{W}/c{seed}.dovy'; o=f'{W}/c{seed}'; res=[]
    for exe in [DOVY]+([DOVYC] if DOVYC else []):
        mark=set(range(N))
        for _ in range(N+1):
            open(f,'w').write(text(fs,mark)); c,x,e=sh([exe,'build',f,'-o',o])
            if c==0: break
            bad={int(m) for m in re.findall(r'error: `e(\d+)` is `@NoCopy`',e)}
            if not bad or re.search(r'error: (?!`e\d+` is `@NoCopy`|could not)',e): return ('BUILD',e[:900])
            mark-=bad
        res.append(mark)
    if len(res)>1 and res[0]!=res[1]: return ('DIFFERS',sorted(res[0]^res[1]))
    mark=res[0]; bad=[]
    open(f,'w').write(text(fs,mark))
    for rel in ([],['--release']):
        c,x,e=sh([DOVY,'build',f,'-o',o]+rel); c,x,e=sh([o],60)
        if c!=0 or x.strip(): bad.append((rel,c,x.split('\n')[:5],e[-200:]))
    os.remove(o); return bad or len(mark)
if __name__=='__main__':
    a,n=int(sys.argv[1]),int(sys.argv[2]); ok=cl=0
    for s in range(a,a+n):
        b=go(s)
        if isinstance(b,int): ok+=1; cl+=b; os.remove(f'{W}/c{s}.dovy')
        else: print('SEED',s,b,flush=True)
    print('ok',ok,'of',n,'marks kept',cl)
