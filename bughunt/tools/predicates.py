#!/usr/bin/env python3
# predicates.py SEED COUNT: random functions over lists, values and numbers of
# types whose condition is a predicate (32.7), changed, copied, joined and passed
# on. What the compiler refuses as not known is taken out; each use that it
# accepts tests the predicate again when it runs. BAD is a condition that was
# taken as met and is not. Settings: DOVY, DOVYC (the refusals are compared where
# it is set), RUNTIME, WORK.
import random,sys,subprocess,os,re
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOVY=os.environ.get('DOVY',R+'/target/release/dovy'); DOVYC=os.environ.get('DOVYC'); W=os.environ.get('WORK','/tmp/predicates'); os.makedirs(W,exist_ok=True)
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src',DOVY_RUNTIME_DIR=os.environ.get('RUNTIME',''),DOVY_VERIFY_MIR='0')
HEAD='''type Sorted = List<Int> where ordered(it)
type Ranked = List<Int> where ordered(it) and it.count > 1
type Even = Int where even(it)
value Pair(pub l: List<Int>, pub n: Int)
type Good = Pair where good(it)
class Box(pub var l: Sorted = Sorted([1, 2]), pub var n: Even = Even(2), pub var p: List<Int> = [2, 1])
fun ordered(xs: List<Int>): Bool {
    for i in 1..<xs.count {
        if xs[i - 1] > xs[i] {
            return false
        }
    }
    return true
}
fun even(n: Int): Bool = n % 2 == 0
fun good(p: Pair): Bool = p.l.count == p.n
fun useL(l: Sorted, at: Int) {
    if not ordered(l) {
        print("BAD $at $l")
    }
}
fun useR(l: Ranked, at: Int) {
    if not ordered(l) or l.count < 2 {
        print("BAD $at $l")
    }
}
fun useE(n: Even, at: Int) {
    if n % 2 != 0 {
        print("BAD $at $n")
    }
}
fun useG(p: Good, at: Int) {
    if p.l.count != p.n {
        print("BAD $at $p")
    }
}
fun askL(l: List<Int>, at: Int): Int requires ordered(l) {
    useL(Sorted(l), at)
    if not ordered(l) {
        print("BAD $at $l")
    }
    return l.count
}
fun sorts(l: inout List<Int>) ensures ordered(l) {
    l.sort()
}
fun adds(l: inout List<Int>, k: Int) {
    l.add(k)
}
fun sorted2(l: List<Int>): List<Int> ensures ordered(result) = l.sorted()
fun evens(n: Int): Even = Even(n * 2)
fun ask(n: Int): Bool = "$n".byteCount > 1
fun apply(f: () -> Unit) {
    f()
}
'''
def gen(seed):
    out=HEAD.split('\n')[:-1]
    for i in range(12):
        r=random.Random(f'{seed}-{i}'); T={'L':['xs','ys'],'E':['a','b'],'G':['p']}; k=[0]
        def L(): return r.choice(T['L']+['o.l','p.l','o.p'])
        def E(): return r.choice(T['E']+['o.n','p.n'])
        def G(): return r.choice(T['G'])
        def cond(): return r.choice([lambda:f'{L()} is Sorted',lambda:f'ordered({r.choice(T["L"])})',lambda:f'{L()} is Ranked',lambda:f'{E()} is Even',lambda:f'even({r.choice(T["E"])})',lambda:f'{G()} is Good',lambda:f'good({G()})',lambda:f'ask({E()})',lambda:f'{r.choice(T["L"])}.count > {r.randint(0,2)}'])()
        def st(d):
            k[0]+=1; at=len(out)*0+i*100+k[0]; j=f'z{k[0]}'; q=r.random()
            if q<.34: return [r.choice([lambda:f'useL({L()}, {at})',lambda:f'useR({L()}, {at})',lambda:f'useE({E()}, {at})',lambda:f'useG({G()}, {at})',lambda:f'_ = askL({L()}, {at})',lambda:f'useL({L()}, {at})',lambda:f'useE({E()}, {at})'])()]
            if q<.58 and d:
                s={x:list(y) for x,y in T.items()}; h=r.choice([lambda:f'if {cond()} {{',lambda:f'if {cond()} and {cond()} {{',lambda:f'if {cond()} or {cond()} {{',lambda:f'if not ({cond()}) {{',lambda:f'for w{k[0]} in 0..<2 {{',lambda:f'while ask({E()}) and {cond()} {{'])()
                b=sum([st(d-1) for _ in range(r.randint(1,3))],[]); T.update({x:list(y) for x,y in s.items()})
                if h.startswith('while') or h.startswith('for') and r.random()<.4: b.append('break')
                if h.startswith('if') and r.random()<.25: b.append('return')
                e=[]
                if h.startswith('if') and r.random()<.4: e=['} else {']+['    '+x for x in st(d-1)]; T.update({x:list(y) for x,y in s.items()})
                return [h]+['    '+x for x in b]+e+['}']
            def new(t,n,x): T[t].append(n); return x
            return r.choice([lambda:[f'require({cond()})'],lambda:[f'require({cond()} and {cond()})'],lambda:[f'{r.choice(["xs","ys","p.l"])}.add({E()})'],lambda:[f'{r.choice(["xs","ys"])}[0] = {E()}'],lambda:[f'adds(&{r.choice(["xs","ys","p.l"])}, {E()})'],lambda:[f'sorts(&{r.choice(["xs","ys","p.l"])})'],lambda:[f'{r.choice(["xs","ys","p.l","o.l","o.p"])} = {L()}'],lambda:[f'{r.choice(["xs","ys"])} = sorted2({L()})'],
              lambda:[f'{r.choice(["a","b","p.n","o.n"])} = {E()}'],lambda:[f'{r.choice(["a","b"])} = evens({E()} & 7)'],lambda:[f'{r.choice(["a","b","p.n"])} += {r.randint(1,2)}'],lambda:[f'p = Pair({L()}, {E()})'],lambda:[f'p = Pair(xs, xs.count)'],lambda:new('L',j,[f'let {j} = {L()}']),lambda:new('E',j,[f'let {j} = {E()}']),lambda:new('G',j,[f'let {j} = p']),lambda:new('L',j,[f'let {j} = sorted2({L()})']),lambda:new('L',j,[f'let {j}: Sorted = Sorted(sorted2({L()}))']),
              lambda:[f'o.p.add({E()})'],lambda:[f'xs.sort()'],lambda:[f'(xs, a) = (ys, b)'],lambda:[f'apply {{ -> useL({r.choice(T["L"][2:] or ["o.l"])}, {at}) }}'],lambda:[f'match {r.choice(T["L"])} {{',f'    m{k[0]} is Sorted -> {{',f'        useL(m{k[0]}, {at})',f'        useL({r.choice(["xs","ys"])}, {at})','    }','    else -> {}','}'],lambda:[f'if let q{k[0]} = 1 {{' if 0 else f'let {j}q = {r.choice(T["L"])} as? Sorted',f'if {j}q != null {{',f'    useL({j}q, {at})','}']])()
        body=sum([st(2) for _ in range(r.randint(4,8))],[])
        out+=[f'fun t{i}(a0: Int, b0: Int, xs0: List<Int>, ys0: List<Int>, o: Box) {{','    var a = a0','    var b = b0','    var xs = xs0','    var ys = ys0','    var p = Pair(xs, a)']+['    '+x for x in body]+['}']
    out+=['fun main() {','    let all: List<List<Int>> = [[], [1, 2], [2, 1], [3], [1, 5, 9], [4, 4, 0]]','    for x in all {','        for y in all {','            for (a, b) in [(0, 1), (2, 13), (3, 10)] {']+[f'                apply {{ -> _ = catchFailure<Unit> {{ t{i}(a, b, x, y, Box()) }} }}' for i in range(12)]+['            }','        }','    }','}']
    return out
def sh(c,t=100):
    try: p=subprocess.run(c,capture_output=True,text=True,env=env,timeout=t,errors='replace'); return p.returncode,p.stdout,p.stderr
    except subprocess.TimeoutExpired: return 'timeout','',''
def go(seed):
    L=gen(seed); f=f'{W}/p{seed}.dovy'; o=f[:-5]; first=True; uses=0
    for _ in range(60):
        open(f,'w').write('\n'.join(L)+'\n'); c,x,e=sh([DOVY,'build',f,'-o',o])
        if first and DOVYC:
            g=lambda t:sorted(re.findall(r'(error: [^\n]*)\n\s*--> [^\n]*:(\d+:\d+)',t)); d=sh([DOVYC,'build',f,'-o',o+'c'])
            if g(d[2])!=g(e): return ('DIFFERS',[z for z in set(g(d[2]))^set(g(e))][:4])
            first=False
        if c==0: break
        hit={int(m) for m in re.findall(r'error: [^\n]*\n\s*--> [^\n]*:(\d+):\d+',e)}
        if not hit: return ('BUILD',e[:600])
        for l in hit:
            z=L[l-1]; ind=z[:len(z)-len(z.lstrip())]
            if not re.match(r'\s*(use|adds|sorts|xs|ys|_ = askL|[a-z.]+ = |apply|let|\(xs|require|[a-z.]+ \+=|p = )',z) and not z.rstrip().endswith('{'): return ('BUILD',l,z,e[:900])
            L[l-1]=ind+'print("")' if not z.rstrip().endswith('{') else re.sub(r'(if|while) .*\{$',r'if ask(a) {',z)
            if z.lstrip().startswith('let '): L[l-1]=z.split('=')[0].split(':')[0]+('= sorted2(xs)' if 'z' in z else '= 1')
    else: return ('LOOP',e[:500])
    uses=sum(bool(re.search(r'\b(use[LREG]|askL)\(',l)) and not l.startswith('fun') for l in L); bad=[]
    for rel in ([],['--release']):
        if rel: sh([DOVY,'build',f,'-o',o]+rel)
        c,x,e=sh([o],60); w=sorted(set(l for l in x.split('\n') if l.startswith('BAD')))
        if c!=0 or w: bad.append((rel,c,w[:4],e[-200:]))
    if bad: return bad
    for z in (f,o): os.remove(z)
    return uses
if __name__=='__main__':
    a,n=int(sys.argv[1]),int(sys.argv[2]); ok=u=0
    for s in range(a,a+n):
        b=go(s)
        if isinstance(b,int): ok+=1; u+=b
        else: print('SEED',s,b,flush=True)
    print('ok',ok,'of',n,'uses accepted',u)
