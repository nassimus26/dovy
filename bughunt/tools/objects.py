#!/usr/bin/env python3
# objects.py SEED COUNT: random functions that make objects with a `close()`,
# keep them in fields, lists, maps, sets, variants and lambdas, take them out,
# replace them and give them back (10.12, 10.15). Every close is printed. The
# program must print the same in dev and release builds (and from DOVYC where it
# is set), close each object once, and end with nothing left and nothing used
# after it was freed (DOVY_CHECK_LEAKS=1). CYCLES=1 makes cycles too, whose objects are closed when
# the collector finds them: the order of the closes is not compared then. Each is
# read once more after the cycle is made (bughunt/cycle_never_closed.dovy).
# Settings: DOVY, DOVYC, RUNTIME, WORK.
import random,sys,subprocess,os,re,collections
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOVY=os.environ.get('DOVY',R+'/target/release/dovy'); DOVYC=os.environ.get('DOVYC'); W=os.environ.get('WORK','/tmp/objects'); os.makedirs(W,exist_ok=True); CY=os.environ.get('CYCLES')
def seen(x): return x if not CY else ([l for l in x.split('\n') if not l.startswith('close')],sorted(l for l in x.split('\n') if l.startswith('close')))
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src',DOVY_RUNTIME_DIR=os.environ.get('RUNTIME',''),DOVY_VERIFY_MIR='0',DOVY_CHECK_LEAKS='1')
HEAD='''class Ids(pub var n: Int = 0)
class Leaf(pub let id: Int) : Closeable {
    pub fun close() {
        print("close $id")
    }
}
class Node(pub var a: Leaf, pub var b: Leaf? = null, pub var next: Node? = null, pub var all: List<Leaf> = [], pub var m: Map<Int, Leaf> = [:], pub var f: (() -> Int)? = null) {
    pub fun first(): Leaf = a
    pub fun put(x: Leaf) {
        a = x
    }
    pub fun trade(x: Leaf): Leaf {
        let old = a
        a = x
        return old
    }
}
value Pair(pub x: Leaf, pub y: Leaf?)
enum Case {
    One(x: Leaf)
    Two(x: Leaf, y: Leaf)
    None2
}
trait Look { fun look(n: Node): Int }
class Quiet : Look { pub fun look(n: Node): Int = n.a.id }
class Greedy(pub var kept: List<Leaf> = []) : Look {
    pub fun look(n: Node): Int {
        kept.add(n.a)
        return n.a.id
    }
}
fun leaf(ids: Ids): Leaf {
    ids.n += 1
    return Leaf(ids.n)
}
fun node(ids: Ids): Node = Node(leaf(ids), leaf(ids))
fun see(n: Node): Int = n.a.id
fun ask(n: Int): Bool = "$n".byteCount > 1
fun same(x: Leaf): Leaf = x
fun swap2(a: inout Leaf, b: inout Leaf) {
    let t = a
    a = b
    b = t
}
fun may(x: Leaf, n: Int): Result<Leaf, String> = if ask(n) { Ok(x) } else { Err("no ${x.id}") }
'''
def gen(seed):
    out=HEAD
    for i in range(12):
        r=random.Random(f'{seed}-{i}'); V={'L':['p','q'],'N':['n'],'Q':['o'],'S':['ls']}; k=[0]; prev=[f't{x}' for x in range(i)]
        def L(d=1):
            c=[lambda:r.choice(V['L']),lambda:r.choice(V['L']),lambda:'leaf(ids)']
            if d: c+=[lambda:f'{N()}.a',lambda:f'({N()}.b ?? {L(0)})',lambda:f'({r.choice(V["S"])}.first ?? {L(0)})',lambda:f'{N()}.first()',lambda:f'({N()}.m[{r.randint(0,2)}] ?? {L(0)})',lambda:f'same({L(0)})',lambda:f'node(ids).a',lambda:f'Pair({L(0)}, {L(0)}).x',lambda:f'(if ask({r.randint(1,20)}) then {L(0)} else {L(0)})',lambda:f'{r.choice(V["Q"])}.x',lambda:f'({r.choice(V["Q"])}.y ?? {L(0)})',lambda:f'{N()}.trade({L(0)})',lambda:f'(may({L(0)}, {r.randint(1,20)}).ok() ?? {L(0)})']
            return r.choice(c)()
        def N(): return r.choice(V['N'])
        def st(d,loop):
            k[0]+=1; j=f'v{k[0]}'; q=r.random(); s=r.choice(V['S'])
            def new(t,x): V[t].append(j); return x
            if q<.25 and d:
                sv={a:list(b) for a,b in V.items()}; h=r.choice([f'if ask({r.randint(1,20)}) {{',f'for i{j} in 0..<{r.randint(1,3)} {{',f'if {N()}.a.id % 2 == 0 {{']); lp=loop or h.startswith('for')
                b=sum([st(d-1,lp) for _ in range(r.randint(1,3))],[]); V.update({a:list(b2) for a,b2 in sv.items()}); el=[]
                if lp and r.random()<.2: b+=[f'if ask({r.randint(1,20)}) {{','    '+r.choice(['break','continue']),'}']
                if r.random()<.12: b.append(f'return {L()}')
                if h.startswith('if') and r.random()<.4: el=['} else {']+['    '+x for x in st(d-1,loop)]; V.update({a:list(b2) for a,b2 in sv.items()})
                return [h]+['    '+x for x in b]+el+['}']
            return r.choice([lambda:new('L',[f'var {j} = {L()}']),lambda:new('L',[f'var {j} = {L()}']),lambda:new('N',[f'let {j} = node(ids)']),lambda:new('N',[f'let {j} = Node({L()}, {L()})']),lambda:new('Q',[f'let {j} = Pair({L()}, {r.choice([L(),"null"])})']),lambda:new('S',[f'var {j} = [{L()}, {L()}]']),lambda:new('S',[f'var {j} = {s}']),
              lambda:[f'{r.choice(V["L"][2:] or ["r"])} = {L()}'],lambda:[f'{N()}.a = {L()}'],lambda:[f'{N()}.b = {r.choice([L(),"null"])}'],lambda:[f'{N()}.put({L()})'],lambda:[f'{N()}.all.add({L()})'],lambda:[f'{N()}.m[{r.randint(0,2)}] = {L()}'],lambda:[f'{N()}.m.remove({r.randint(0,2)})'],lambda:[f'{N()}.all = {s}'],lambda:[f'{s}.add({L()})'] if s!='ls' else [f'print({s}.count)'],lambda:[f'if not {s}.isEmpty {{',f'    let {j} = {s}.removeLast()',f'    print({j}?.id ?? 0)','}'] if s!='ls' else [f'print({N()}.all.count)'],
              lambda:[f'print({L()}.id)'],lambda:[f'print(see({N()}))'],lambda:[f'print({r.choice(["quiet","greedy"])}.look({N()}))'],lambda:[f'for {j} in {s} {{',f'    print({j}.id)','}'],lambda:[f'let {j} = Case.{r.choice([f"One({L()})",f"Two({L()}, {L()})"])}',f'match {j} {{','    One(x) -> print("one ${x.id}")','    Two(x, y) -> {','        r = y','    }','    None2 -> {}','}'],lambda:[f'match may({L()}, {r.randint(1,20)}) {{','    Ok(x) -> {','        r = x','    }','    Err(e) -> print(e)','}'],
              lambda:[f'let {j}c = {L()}',f'{N()}.f = {{ -> {j}c.id }}'],lambda:[f'let {j}f = {N()}.f ?? {{ -> -1 }}',f'print({j}f())'],lambda:[f'{j}n.next = {j}n' if 0 else f'{N()}.next = node(ids)'],lambda:[f'{N()}.next = null'],lambda:[f'swap2(&{N()}.a, &r)'],lambda:[f'var {j}o = {r.choice(V["Q"])}',f'{j}o.x = {L()}',f'r = {j}o.x' if r.random()<.5 else f'print({j}o.x.id)'],lambda:[f'for ({j}k, {j}) in {N()}.m {{',f'    print({j}.id)',f'    {r.choice(["r = "+j,"n.b = "+j,"print("+j+"k)"])}','}'],
              lambda:[f'if {s}.count > 1 {{',f'    {s}[0] = {L()}',f'    {s}.swap(0, 1)','}'] if s!='ls' else [f'print({s}[1].id)'],lambda:[f'{s}.insert(0, {L()})'] if s!='ls' else [f'r = {s}[0]'],lambda:[f'{s}.removeWhere {{ it.id % 3 == 0 }}'] if s!='ls' else [f'r = {s}[1]'],lambda:new('S',[f'var {j} = {s}.map {{ x -> {r.choice(["x","same(x)"])} }}']),lambda:new('S',[f'var {j} = {s}.reversed()']),lambda:[f'{N()}.all.clear()'],
              lambda:[f'print({N()}.all.map({{ it.id }}))'],lambda:[f'let {j}t = ({L()}, {L()})',f'r = {j}t.{r.randint(0,1)}'],lambda:[f'let ({j}a, {j}b) = ({L()}, {L()})',f'n.b = {j}b',f'print({j}a.id)'],lambda:[f'let {j}z = {N()}.b',f'if {j}z != null {{',f'    n.b = null',f'    r = {j}z','}'],lambda:[f'n.a = n.b ?? n.a'],lambda:[f'n.b = n.a'],lambda:[f'let {j}w = {N()}.next?.b',f'print({j}w?.id ?? 0)'],*([lambda:(lambda a,b:[f'{a}.next = {b}',f'print({a}.a.id + {b}.a.id)'])(N(),N()),lambda:(lambda a:[f'{a}.f = {{ -> {a}.a.id }}',f'print({a}.a.id)'])(N())] if CY else []),lambda:[f'print({N()}.next?.a?.id ?? 0)'],lambda:[f'let {j}l = {s}.filter {{ it.id % 2 == 0 }}',f'print({j}l.count)'],lambda:[f'let {j}g = {L()}',f'let {j}h = {{ -> {j}g }}',f'r = {j}h()'],lambda:[f'_ = catchFailure<Unit> {{',f'    let {j}x = node(ids)',f'    if ask({r.randint(1,20)}) {{','        fail("f")','    }',f'    print({j}x.a.id)','}'],
              lambda:(lambda a,b:[f'swap2(&{a}, &{b})'] if a!=b else [f'{a} = leaf(ids)'])(*(r.sample(V['L'][2:]+['r'],2) if len(V['L'])>2 else ('r','r'))),*([lambda:[f'r = {r.choice(prev)}(ids, {L()}, {L()}, {N()}, {r.choice(V["Q"])}, {s}, quiet, greedy)']]*3 if prev else [])])()
        start=L(); body=sum([st(2,False) for _ in range(r.randint(4,9))],[])
        out+=f'fun t{i}(ids: Ids, p: Leaf, q: Leaf, n: Node, o: Pair, ls: List<Leaf>, quiet: Quiet, greedy: Greedy): Leaf {{\n    var r = {start}\n'+'\n'.join('    '+l for l in body)+f'\n    return {r.choice(["r","r","p","q","n.a"])}\n}}\n'
    out+='fun main() {\n    let ids = Ids()\n    for turn in 0..<2 {\n'+''.join(f'        print("= t{i}")\n        {{\n' .replace('        {\n','')+f'        run(ids, {{ p, q, n, o, ls, g -> t{i}(ids, p, q, n, o, ls, Quiet(), g) }})\n' for i in range(12))+'    }\n    print("made ${ids.n}")\n}\nfun run(ids: Ids, f: (Leaf, Leaf, Node, Pair, List<Leaf>, Greedy) -> Leaf) {\n    let g = Greedy()\n    let x = f(leaf(ids), leaf(ids), node(ids), Pair(leaf(ids), leaf(ids)), [leaf(ids), leaf(ids)], g)\n    print("gives ${x.id} kept ${g.kept.count}")\n}\n'
    return out
def sh(c,t=100):
    try: p=subprocess.run(c,capture_output=True,text=True,env=env,timeout=t,errors='replace'); return p.returncode,p.stdout,p.stderr
    except subprocess.TimeoutExpired: return 'timeout','',''
def go(seed):
    f=f'{W}/o{seed}.dovy'; o=f[:-5]; open(f,'w').write(gen(seed)); first=None; bad=[]
    for exe in [DOVY]+([DOVYC] if DOVYC else []):
        for rel in ([],['--release']):
            c,x,e=sh([exe,'build',f,'-o',o]+rel)
            if c!=0: return ('BUILD',os.path.basename(exe),e[:900])
            a=sh([o],60)
            if a[0]!=0 or a[2].strip(): bad.append(('RUN',os.path.basename(exe),rel,a[0],a[2][:500]))
            if first is None:
                first=a[1]; n=int((re.findall(r'made (\d+)',a[1]) or ['0'])[0]); C=collections.Counter(re.findall(r'^close (\d+)$',a[1],re.M))
                wrong=[i for i in range(1,n+1) if C[str(i)]!=1]
                if wrong: bad.append(('CLOSED',[(i,C[str(i)]) for i in wrong[:5]]))
            elif seen(a[1])!=seen(first): bad.append(('OUTPUT',os.path.basename(exe),rel,[(i,p,q) for i,(p,q) in enumerate(zip(first.split('\n'),a[1].split('\n'))) if p!=q][:2]))
    if bad: return bad
    for z in (f,o): os.remove(z)
    return n
if __name__=='__main__':
    a,n=int(sys.argv[1]),int(sys.argv[2]); ok=k=0
    for s in range(a,a+n):
        b=go(s)
        if isinstance(b,int): ok+=1; k+=b
        else: print('SEED',s,b,flush=True)
    print('ok',ok,'of',n,'objects',k)
