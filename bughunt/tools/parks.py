#!/usr/bin/env python3
# parks.py SEED COUNT: random functions that reach a `sleep` or another wait
# through what the language calls by itself (show, close, compare, hash, a
# getter, a guard, a default argument, an iterator, a lazy let, a trait, a
# lambda), and what `dovy check --effects` says of each. On one thread, another
# fiber counts while the function waits: PARKS is a function said to never park
# that did. Settings: DOVY, DOVYC (compared where it is set), RUNTIME, WORK.
import random,sys,subprocess,os,re,concurrent.futures as cf
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOVY=os.environ.get('DOVY',R+'/target/release/dovy'); DOVYC=os.environ.get('DOVYC'); W=os.environ.get('WORK','/tmp/parks'); os.makedirs(W,exist_ok=True)
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src',DOVY_RUNTIME_DIR=os.environ.get('RUNTIME',''),DOVY_VERIFY_MIR='0',DOVY_THREADS='1')
def sh(c,t=200):
    try: p=subprocess.run(c,capture_output=True,text=True,env=env,timeout=t,errors='replace'); return p.returncode,p.stdout,p.stderr
    except subprocess.TimeoutExpired: return 'timeout','',''
N=18
# Each kind of type comes in a quick and a slow form.
def types():
    o=''
    for q,w in (('Q',''),('S','sleep(50us)')):
        b=f'\n        {w}' if w else ''
        o+=f'''class Show{q}(pub var n: Int) {{
    pub fun show(): String {{{b}
        return "s"
    }}
}}
class Close{q}(pub var n: Int) : Closeable {{
    pub fun close() {{{b}
        n = 0
    }}
}}
value Ord{q}(pub n: Int) : Ord {{
    pub override fun compare(other: Ord{q}): Int {{{b}
        return n.compare(other.n)
    }}
}}
value Add{q}(pub n: Int) : Add<Add{q}, Add{q}> {{
    pub fun add(other: Add{q}): Add{q} {{{b}
        return Add{q}(n)
    }}
}}
class Get{q}(var k: Int, pub var g: Int = 1) {{
    pub get n: Int {{{b}
        return k
    }}
    set g(v) {{{b}
        field = v
    }}
    pub fun with(a: Int = later{q}()): Int = a
}}
class Run{q} : Work {{
    pub fun work(n: Int): Int {{{b}
        return n
    }}
}}
class Steps{q}(pub let n: Int) {{
    pub fun iterator(): It{q} = It{q}(n)
}}
value It{q}(left: Int) {{
    pub mut fun next(): Int? {{{b}
        if left <= 0 {{
            return null
        }}
        left -= 1
        return left
    }}
}}
lazy let late{q}: Int = later{q}()
fun later{q}(): Int {{{b}
    return 3
}}
annotation Wrap{q} on Function {{
    comptime fun apply(target: FunctionDecl) = target.wrap {{ call ->{b.replace("        ","        ")}
        call.proceed()
    }}
}}
@Wrap{q}
fun wrapped{q}(n: Int): Int = n
'''
    return o
HEAD='''import sync.{Atomic, ConcurrentMap}
trait Work { fun work(n: Int): Int }
fun apply(f: (Int) -> Int, k: Int): Int = f(k)
fun generic<T: Work>(w: T, n: Int): Int = w.work(n)
fun dynamic(w: any Work, n: Int): Int = w.work(n)
fun larger<T: Ord>(a: T, b: T): Bool = a > b
fun text<T: Show>(x: T): Int = "$x".byteCount
shared class Lock(var n: Int = 0) {
    pub fun put(k: Int): Int {
        n = k
        return n
    }
    pub fun wait(k: Int): Int {
        waitUntil { n >= k }
        return n
    }
}
'''+types()
def gen(seed):
    r=random.Random(seed); out=[]; names=[]
    for i in range(N):
        L=[]
        for k in range(r.randint(1,3)):
            q=r.choice('QQQS'); j=f'v{k}'; v=r.choice('ab')
            c=[lambda:[f'n += "${{Show{q}({v})}}".byteCount'],lambda:[f'n += text(Show{q}({v}))'],lambda:[f'let {j} = Close{q}({v})',f'n += {j}.n'],lambda:[f'var {j} = [Close{q}({v})]',f'{j}.clear()'],lambda:[f'if larger(Ord{q}({v}), Ord{q}(b)) {{','    n += 1','}'],lambda:[f'n += [Ord{q}({v}), Ord{q}(2)].sorted().count'],lambda:[f'n += ([Ord{q}({v}), Ord{q}(2)].max() ?? Ord{q}(1)).n'],
               lambda:[f'n += (Add{q}({v}) + Add{q}(b)).n'],lambda:[f'n += Get{q}({v}).n'],lambda:[f'Get{q}({v}).g = b'],lambda:[f'n += Get{q}({v}).with()'],lambda:[f'n += Get{q}({v}).with(3)'],lambda:[f'n += generic(Run{q}(), {v})'],lambda:[f'n += Run{q}().work({v})'],lambda:[f'for {j} in Steps{q}(2) {{',f'    n += {j}','}'],
               lambda:[f'n += late{q}'],lambda:[f'n += wrapped{q}({v})'],lambda:[f'n += apply({{ x -> x + later{q}() }}, {v})'],lambda:[f'n += [1, 2].map({{ x -> x + later{q}() }}).count'],lambda:['n += Lock().put(b)'],lambda:['n += Lock(5).wait(%s)'%r.choice(['1','3'])],lambda:[f'n += catchFailure<Int> {{ later{q}() }}.ok() ?? 0'],
               lambda:[f'let {j} = Channel<Int>(capacity = 1)',f'{j}.trySend(a)','n += 1'],lambda:[f'let {j} = Channel<Int>(capacity = 1)',f'{j}.send(a)','n += 1'],lambda:[f'let {j}: Atomic<Int> = Atomic(1)',f'n += {j}.update {{ it + 1 }}'],lambda:[f'let {j}: ConcurrentMap<Int, Int> = ConcurrentMap()',f'{j}[1] = 1',f'n += {j}[1] ?? 0'],lambda:[f'let {j} = later{q}',f'n += {j}()'],lambda:[f'let {j}: Close{q}? = if a > 1 {{ Close{q}(1) }} else {{ null }}',f'n += {j}?.n ?? 0'],
               lambda:[f'let {j} = [Close{q}(1), Close{q}(2)]',f'n += {j}.filter {{ it.n > 1 }}.count'],lambda:[f'use {j} = Close{q}(a)',f'n += {j}.n'],lambda:['n += a & b'],lambda:['if a > b {','    return n','}'],lambda:[f'n += [{v}, 2].sortedBy {{ x -> x + later{q}() }}.count'],
               *([lambda:[f'n += {r.choice(names)}(b, a)']]*5 if names else [])]
            L+=r.choice(c)()
        out.append(f'pub fun e{i}(a: Int, b: Int): Int {{\n    var n = 0\n    '+'\n    '.join(L)+'\n    return n\n}'); names.append(f'e{i}')
    return HEAD+'\n'.join(out)+'\n'
def effects(exe,f):
    with cf.ThreadPoolExecutor(3) as ex: rs=list(ex.map(lambda i:sh([exe,'check',f,'--effects',f'e{i}']),range(N)))
    return {f'e{i}':'never parks' not in x for i,(c,x,e) in enumerate(rs) if 'parks' in x or 'may park' in x},rs[0][1]+rs[0][2]
MAIN='''fun one(name: String, never: Bool, c: Atomic<Int>, body: () -> Int) {
    var waited = 0
    for i in 0..<4 {
        let before = c.load()
        _ = body()
        if c.load() != before {
            waited += 1
        }
    }
    if never and waited > 0 {
        print("PARKS $name $waited")
    }
    if not never and waited > 0 {
        print("seen")
    }
}
'''
def go(seed):
    src=gen(seed); f=f'{W}/k{seed}.dovy'
    calls=lambda ef:''.join(f'            one("e{i}", {str(not ef.get(f"e{i}",True)).lower()}, c, {{ -> e{i}(a, b) }})\n' for i in range(N))
    def write(ef): open(f,'w').write(src+MAIN+'fun main() {\n    let c: Atomic<Int> = Atomic(0)\n    let stop: Atomic<Bool> = Atomic(false)\n    async {\n        while not stop.load() {\n            _ = c.update { it + 1 }\n            sleep(1us)\n        }\n    }\n    sleep(1ms)\n    for a in [1, 5] {\n        for b in [2, 0] {\n'+calls(ef)+'        }\n    }\n    stop.store(true)\n}\n')
    write({}); ef,x=effects(DOVY,f)
    if len(ef)!=N: return ('CHECK',len(ef),x[:1500])
    if DOVYC:
        d=effects(DOVYC,f)[0]
        if d!=ef: return ('DIFFERS',[k for k in ef if ef[k]!=d.get(k)][:5])
    write(ef); o=f'{W}/k{seed}'; bad=[]; seen=0
    for rel in ([],['--release']):
        c,x,e=sh([DOVY,'build',f,'-o',o]+rel)
        if c!=0: return ('BUILD',e[:900])
        c,x,e=sh([o],60); w=[l for l in x.split('\n') if l.startswith('PARKS')]; seen+=x.count('seen')
        if c!=0 or w: bad.append((rel,c,w[:6],e[-200:]))
    os.remove(o); return bad or (sum(not v for v in ef.values()),seen)
if __name__=='__main__':
    a,n=int(sys.argv[1]),int(sys.argv[2]); ok=cl=sn=0
    for s in range(a,a+n):
        b=go(s)
        if isinstance(b,tuple) and isinstance(b[0],int): ok+=1; cl+=b[0]; sn+=b[1]; os.remove(f'{W}/k{s}.dovy')
        else: print('SEED',s,b,flush=True)
    print('ok',ok,'of',n,'said to never park',cl,'waits seen',sn)
