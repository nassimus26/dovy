#!/usr/bin/env python3
# effects.py SEED COUNT: random functions, and what `dovy check --effects` says of
# each against what it does: one that never fails must not fail, and one that
# never allocates must not allocate, in dev and release builds (chapter 34).
# They are `pub`: what a private one is given is known from its callers.
# FAILS and ALLOCATES are wrong claims. Settings: DOVY, DOVYC (compared where it
# is set), RUNTIME (the runtime library, for DOVYC), WORK.
import random,sys,subprocess,os,re,concurrent.futures as cf
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOVY=os.environ.get('DOVY',R+'/target/release/dovy'); DOVYC=os.environ.get('DOVYC'); W=os.environ.get('WORK','/tmp/effects'); os.makedirs(W,exist_ok=True)
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src',DOVY_RUNTIME_DIR=os.environ.get('RUNTIME',''),DOVY_VERIFY_MIR='0')
def sh(c,t=200):
    try: p=subprocess.run(c,capture_output=True,text=True,env=env,timeout=t,errors='replace'); return p.returncode,p.stdout,p.stderr
    except subprocess.TimeoutExpired: return 'timeout','',''
HEAD='''import perf
type Small = Int where it in -100..100
type Full = List<Int> where it.count > 0
trait Shape { fun area(k: Int): Int }
class Sq(pub var n: Int) : Shape {
    pub fun area(k: Int): Int = (n & 15) * (k & 15)
}
class Str(pub var s: String) : Shape {
    pub fun area(k: Int): Int = "$s$k".byteCount
}
value P(pub x: Int, pub y: Int)
value Q(pub s: String, pub p: P?)
enum E { A(n: Int), B(s: String), C }
class Box(pub var n: Int = 0, pub var xs: List<Int> = [], pub var s: String = "", pub var m: Map<Int, Int> = [:], pub var g: Int = 0, pub var last: P? = null) {
    set g(v) {
        require(v < 1000)
        field = v
    }
    pub lazy let late: Int = n & 7
    pub fun put(v: Int) {
        n = v
    }
    pub get twice: Int = n &* 2
}
fun small(v: Small): Int = v
fun first(v: Full): Int = v[0]
fun pick(k: Int): any Shape = if k & 1 == 0 { Sq(k) } else { Str("s") }
fun apply(f: (Int) -> Int, k: Int): Int = f(k)
'''.replace('&*','*')
def gen(seed):
    r=random.Random(seed); n=lambda:r.choice(['0','1','2','3','7','-1','100']); out=[]
    names=[]
    for i in range(16):
        vs=['a','b']; L=[]; k=[0]
        def v(): return r.choice(vs)
        def e(d=1):
            q=r.random()
            if q<.35 or d<0: return v()
            if q<.45: return n()
            return r.choice([lambda:f'({e(d-1)} & {r.choice(["7","15","255"])})',lambda:f'({e(d-1)} {r.choice(["+","-","*"])} {e(d-1)})',lambda:f'(({e(d-1)} & 255) {r.choice(["+","-","*"])} {n()})',lambda:f'({e(d-1)} {r.choice(["/","%"])} {r.choice(["2","3","7",v()])})',lambda:'xs.count',lambda:'s.byteCount',lambda:'o.n',lambda:'o.twice',lambda:'o.late',
              lambda:f'min({v()}, {n()})',lambda:f'(m[{v()}] ?? {v()})',lambda:f'(xs.first ?? {n()})',lambda:'(xs.last ?? 0)',lambda:f'(if {v()} > {n()} then {v()} else {n()})',lambda:f'{v()}.wrappingAdd({v()})',lambda:f'p.x'])()
        def st(d):
            k[0]+=1; j=f'v{len(L)}_{k[0]}_{r.randint(0,999)}'; q=r.random(); c=f'{v()} {r.choice(["<",">","==","<=",">="])} {r.choice([n(),v(),"xs.count"])}'
            if q<.3: t=[f'let {j} = {e(2)}']; vs.append(j); return t
            if q<.45 and d:
                keep=len(vs); a=sum([st(d-1) for _ in range(r.randint(1,2))],[]); del vs[keep:]; return [f'if {c} {{']+['    '+x for x in a]+['}']
            if q<.52 and d:
                keep=len(vs); vs.append('i'+j); a=sum([st(d-1) for _ in range(r.randint(1,2))],[]); del vs[keep:]; return [f'for i{j} in 0..<{r.choice(["3","xs.count","(a & 3)"])} {{']+['    '+x for x in a]+['}']
            t=[lambda:[f'if {v()} >= 0 and {v()} < xs.count {{',f'    o.n = xs[{v()}]','}'],lambda:[f'if {(w:=v())} in 0..<xs.count {{',f'    o.n = xs[{w}]','}'],lambda:[f'o.n = {e()}'],lambda:[f'o.put({e()})'],lambda:[f'o.xs.add({v()})'],lambda:['o.xs = xs'],lambda:[f'o.g = {v()}'],lambda:[f'o.last = P({v()}, {n()})'],
               lambda:[f'let {j} = "${{{v()}}}"',f'o.n = {j}.byteCount'],lambda:['o.s = s'],lambda:['o.s = o.s + s'],lambda:[f'let {j} = P({v()}, {v()})',f'o.n = {j}.x'],lambda:[f'let {j} = Q(s, P({v()}, 1))',f'o.n = {j}.p?.y ?? 0'],lambda:[f'let {j}: any Shape = Sq({v()})',f'o.n = {j}.area({v()})'],lambda:[f'o.n = pick({v()}).area({v()})'],
               lambda:[f'o.n = apply({{ q -> q {r.choice(["&","+"])} {n()} }}, {v()})'],lambda:[f'o.n = apply({{ q -> q & {v()} }}, 3)'],lambda:[f'if {(w:=v())} is Small {{',f'    o.n = small({w})','}'],lambda:['if xs is Full {','    o.n = first(xs)','}'],lambda:[f'o.n = small({v()} & 63)'],lambda:[f'o.m[{v()}] = {v()}'],lambda:['let %s = xs.copy()'%j,f'o.n = {j}.count'],lambda:['for %s in xs {'%j,f'    o.n = {j}','}'],lambda:['for %s in s.chars() {'%j,f'    o.n = Int({j})','}'],
               lambda:[f'let {j} = E.A({v()})',f'match {j} {{','    A(z) -> {','        o.n = z','    }','    else -> {}','}'],lambda:[f'let {j} = [{v()}, {v()}]',f'o.n = {j}[{r.choice(["0","1",v()])}]'],lambda:[f'o.n = Int(u8({v()} & 255))'],lambda:[f'o.n = Int(u8({v()}))'],lambda:[f'if {c} {{',f'    return {v()}','}'],lambda:[f'o.n = xs.sum()'],lambda:[f'o.n = xs.max() ?? 0'],lambda:[f'if xs.any({{ it > {v()} }}) {{','    o.n = 1','}'],lambda:[f'o.n = "abc".byteCount'],lambda:[f'if s == "ab" or s.startsWith("a") {{','    o.n = 2','}'],lambda:[f'var {j} = p',f'{j}.x = {v()}',f'o.n = {j}.x'],lambda:[f'o.n = ({v()} & 255) << ({v()} & 7)'],lambda:[f'o.n = {v()} << {v()}'],lambda:[f'o.n = -{v()}'],
               *([lambda:[f'o.n = {r.choice(names)}({v()}, {v()}, xs, s, o, m, p)']]*6 if names else [])]
            return r.choice(t)()
        for _ in range(r.randint(1,3)): L+=st(2)
        out.append(f'pub fun e{i}(a: Int, b: Int, xs: List<Int>, s: String, o: Box, m: Map<Int, Int>, p: P): Int {{\n    '+'\n    '.join(L)+f'\n    return {r.choice(vs[:2]+["o.n","0"])}\n}}'); names.append(f'e{i}')
    return HEAD+'\n'.join(out)+'\n'
def effects(exe,f):
    with cf.ThreadPoolExecutor(3) as ex: rs=list(ex.map(lambda i:sh([exe,'check',f,'--effects',f'e{i}']),range(16)))
    ef={f'e{i}':' '.join(l.strip().split(':')[0] for l in x.split('\n') if re.match(r'  (never|may) ',l)) for i,(c,x,e) in enumerate(rs) if 'never' in x or 'may' in x}
    return max(c for c,x,e in rs),ef,rs[0][1]+rs[0][2]
MAIN='''fun one(name: String, never: String, body: () -> Int) {
    let f = catchFailure<Unit> { hold += body() & 1 }
    if not f.isOk() and never.contains("F") {
        print("FAILS $name ${f.err()?.message}")
    }
    if f.isOk() and never.contains("A") {
        // It may fail the second time, since what it changed is another now.
        _ = catchFailure<Unit> {
            _ = body()
            let c = perf.costOf({ -> body() })
            if c.allocatedBlocks > 0 {
                print("ALLOCATES $name ${c.allocatedBlocks}")
            }
        }
    }
}
'''.replace('hold += body() & 1','_ = body()')
def go(seed):
    src=gen(seed); f=f'{W}/f{seed}.dovy'; open(f,'w').write(src+'fun main() {\n'+''.join(f'    print(e{i}(1, 2, [], "", Box(), [:], P(1, 2)))\n' for i in range(16))+'}\n'); c,ef,x=effects(DOVY,f)
    if c!=0 or len(ef)!=16: return ('CHECK',c,len(ef),x[:500])
    if DOVYC:
        d=effects(DOVYC,f)
        if d[1]!=ef: return ('DIFFERS',[(k,ef[k],d[1].get(k)) for k in ef if ef[k]!=d[1].get(k)][:3])
    calls=''; claims=0
    for k,t in ef.items():
        nv=('' if 'may fail' in t else 'F')+('' if 'may allocate' in t else 'A'); claims+=len(nv)
        if nv: calls+=f'                one("{k}", "{nv}", {{ -> {k}(a, b, xs, s, o, m, p) }})\n'
    o=f'{W}/f{seed}'; big='9223372036854775807'
    open(f,'w').write(src+MAIN+f'fun main() {{\n    for a in [0, 1, -1, 5, 300, {big}, -{big} - 1] {{\n        for b in [0, 2, -3, {big}, -{big} - 1] {{\n            for k in 0..3 {{\n                let all: List<List<Int>> = [[], [1], [4, 2], [{big}, 1, -9]]\n                let xs = all[k]\n                let s = ["", "ab", "x\u00e9", "abc"][k]\n                let o = Box(b, [], s, [:])\n                let m: Map<Int, Int> = [1: 5, 2: {big}]\n                let p = P(a, b)\n{calls}            }}\n        }}\n    }}\n}}\n')
    bad=[]
    for rel in ([],['--release']):
        c,x,e=sh([DOVY,'build',f,'-o',o]+rel)
        if c!=0: return ('BUILD',rel,e[:400])
        c,x,e=sh([o],60); w=sorted(set(re.sub(r' \d+$','',l) for l in x.split('\n') if l))
        if c!=0 or w: bad.append((rel,c,w[:4],e[-200:]))
    os.remove(o)
    return bad or claims
if __name__=='__main__':
    a,n=int(sys.argv[1]),int(sys.argv[2]); ok=cl=0
    for s in range(a,a+n):
        b=go(s)
        if isinstance(b,int): ok+=1; cl+=b; os.remove(f'{W}/f{s}.dovy')
        else: print('SEED',s,b,flush=True)
    print('ok',ok,'of',n,'claims',cl)
