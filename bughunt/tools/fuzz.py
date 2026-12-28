#!/usr/bin/env python3
# fuzz.py SEED COUNT [dovyc] [rel] [dovycrel]: random programs over facts and
# contracts (chapter 32). Each value of a type with a condition, each `requires`,
# index, division, sum and test is compared at run time with one that the compiler
# cannot reason about. BAD, BADREQ: a false proof. UNCHECKED: a check that was
# needed is gone. NEVER: a call was refused as impossible, and is possible.
# Settings: DOVY, DOVYC (the compilers), RUNTIME (the directory of the runtime
# library, for DOVYC), WORK (where programs go), LOOPS=1 (contracts in loops too),
# OBJ=1 (values, objects, maps and strings), FTY=i8 (small integers).
import random,sys,subprocess,os,re
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))));W=os.environ.get('WORK','/tmp/fuzz');os.makedirs(W,exist_ok=True)
DOVY=os.environ.get('DOVY',R+'/target/release/dovy');DOVYC=os.environ.get('DOVYC','dovyc')
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src',DOVY_RUNTIME_DIR=os.environ.get('RUNTIME',''),DOVY_VERIFY_MIR='0')
OBJ=os.environ.get('OBJ');LOOPS=os.environ.get('LOOPS');TY=os.environ.get('FTY','Int');FZ='fz' if TY=='Int' else 'fz'+TY
CONDS=[('It','it >= 1',lambda v:v>=1),('Dig','it in 0..9',lambda v:0<=v<=9),('Neg','it < 0',0),('Nz','it != 0',0),('Mid','it in -3..3',0),('Odd','it <= -5 or it >= 5',0),('Small','it <= 4',0),('Two','it == 2 or it in 7..8',0)]
LC=[('Full','it.count > 0'),('Pair','it.count == 2'),('Many','it.count >= 3'),('Empty','it.count < 1')]
HEAD=''
for n,c,_ in CONDS:
    t=c.replace('it in -3..3','it >= -3 and it <= 3').replace('it in 0..9','it >= 0 and it <= 9').replace('it in 7..8','it >= 7 and it <= 8').replace('it','v')
    HEAD+=f'type {n} = Int where {c}\nfun as{n}(v: {n}, at: Int) {{\n    let ok = opaque(v)\n    if not ({t.replace("v","ok")}) {{\n        print("BAD $at {n} $ok")\n    }}\n}}\n'
    HEAD+=f'fun is{n}(v: Int, at: Int) {{\n    if {t} {{\n        print("NEVER $at {n} $v")\n    }} else {{\n        fail("n")\n    }}\n}}\n'
for n,c in LC:
    t=c.replace('it.count','k')
    HEAD+=f'type {n} = List<Int> where {c}\nfun as{n}(v: {n}, at: Int) {{\n    let k = opaque(v.count)\n    if not ({t}) {{\n        print("BAD $at {n} $k")\n    }}\n}}\n'
    HEAD+=f'fun is{n}(v: List<Int>, at: Int) {{\n    let k = v.count\n    if {t} {{\n        print("NEVER $at {n} $k")\n    }} else {{\n        fail("n")\n    }}\n}}\n'
HEAD+='''fun wide(n: Int): Wide = "$n".toWide() ?? 99999
fun opaqueBool(b: Bool): Bool = "$b" == "true"
fun opaque(n: Int): Int = "$n".toInt() ?? 99999
fun zero(x: inout Int): Bool {
    x = 0
    return true
}
fun bump(x: inout Int, by: Int): Int {
    x += by
    return x
}
fun drop(xs: inout List<Int>): Int {
    xs.removeLast()
    return xs.count
}
fun maybe(n: Int): Int? = if n % 2 == 0 then n else null
fun okay(n: Int): Result<Int, String> = if n % 3 != 0 then Ok(n) else Err("no")
fun low(n: Int): Dig = clamp(n, 0, 9)
'''
CF=[('a < b','result > a and result <= b','a + 1'),
 ('a + b >= 3 or a == b','result == a * 2 - b','a * 2 - b'),
 ('a in 0..b','result * 2 <= b and result >= 0','if a < b / 2 then a else b / 2'),
 ('not (a > 4 and b < 0)','result >= a and result >= b and (result == a or result == b)','if a > b then a else b'),
 ('a != b','result != 0 and a + result == b','b - a'),
 ('b - a * 3 > -2','result < a or result > b + 1','if b % 2 == 0 then a - 1 else b + 2')]
def tst(c): return c
for k,(rq,en,ex) in enumerate(CF):
    o=lambda t: re.sub(r'\b(a|b|result)\b',r'o\1',t)
    HEAD+=f"""fun c{k}(a: Int, b: Int, at: Int): Int
    requires {rq}
    ensures {en}
{{
    let oa = opaque(a)
    let ob = opaque(b)
    if not ({o(rq)}) {{
        print("BADREQ $at c{k} $a $b")
    }}
    return {ex}
}}
fun n{k}(a: Int, b: Int, at: Int): Int {{
    let oa = opaque(a)
    let ob = opaque(b)
    if {o(rq)} {{
        print("NEVER $at c{k} $a $b")
    }} else {{
        fail("n")
    }}
    return {ex}
}}
fun lc{k}(xs: List<Int>, a: Int, at: Int): List<Int>
    requires xs.count + a > {k}
    ensures result.count == xs.count + 1
{{
    if opaque(xs.count) + opaque(a) <= {k} {{
        print("BADREQ $at lc{k} $a")
    }}
    var out = xs
    out.add(a)
    return out
}}
fun ln{k}(xs: List<Int>, a: Int, at: Int): List<Int> {{
    if opaque(xs.count) + opaque(a) > {k} {{
        print("NEVER $at lc{k} $a")
    }} else {{
        fail("n")
    }}
    var out = xs
    out.add(a)
    return out
}}
"""
IOF=[('x > by','x == old(x) - by and result > x','x -= by','x + 1'),
 ('x + by >= 0 or x == by','(x == old(x) + 1 and result == 1) or (x == old(x) and result == 0)','let odd = opaque(by) % 2 != 0\n    if odd { x += 1 }','if odd then 1 else 0'),
 ('by <= 9','x >= by and x >= old(x) and result == old(x) + by','let was = x\n    if x < by { x = by }','was + by'),
 ('x != by','x == by and result == old(x)','let was = x\n    x = by','was')]
for k,(rq,en,bd,ex) in enumerate(IOF):
    o=lambda t: re.sub(r'\bby\b','ob',re.sub(r'\bx\b','ox',t))
    for p,neg,word in (('p','not ','BADREQ'),('q','','NEVER')):
        cl=f"\n    requires {rq}\n    ensures {en}" if p=='p' else ''
        HEAD+=f"""fun {p}{k}(x: inout Int, by: Int, at: Int): Int{cl}
{{
    let ox = opaque(x)
    let ob = opaque(by)
    if {neg}({o(rq)}) {{
        print("{word} $at p{k} $x $by")
    }}{" else { fail(" + chr(34) + "n" + chr(34) + ") }" if p == "q" else ""}
    {bd}
    return {ex}
}}
"""
for p,neg,word in (('pl','not ','BADREQ'),('ql','','NEVER')):
    cl="\n    requires xs.count > 0 and by != 0\n    ensures xs.count == old(xs.count) - 1 and result == old(xs.count) * 2" if p=='pl' else ''
    HEAD+=f"""fun {p}0(xs: inout List<Int>, by: Int, at: Int): Int{cl}
{{
    if {neg}(opaque(xs.count) > 0 and opaque(by) != 0) {{
        print("{word} $at pl0 ${{xs.count}} $by")
    }}{" else { fail(" + chr(34) + "n" + chr(34) + ") }" if p == "ql" else ""}
    let was = xs.count
    xs.removeLast()
    return was * 2
}}
"""
if TY=='Int': HEAD+="""type Span = Raw where it.lo <= it.hi
value Raw(lo: Int, hi: Int, xs: List<Int>) {
    pub mut fun grow(by: Int, at: Int): Int
        requires by >= 0
        ensures hi == old(hi) + by and lo == old(lo) and result == hi - lo
    {
        if opaque(by) < 0 {
            print("BADREQ $at grow $by")
        }
        hi += by
        return hi - lo
    }
    pub mut fun flip()
        ensures lo == old(hi) and hi == old(lo) and xs.count == old(xs.count)
    {
        let k = lo
        lo = hi
        hi = k
    }
    pub mut fun push(n: Int)
        ensures xs.count == old(xs.count) + 1
    {
        xs.add(n)
    }
}
class Obj(pub var n: Int, pub let cap: Int, pub var raw: Raw) {
    pub fun put(k: Int, at: Int): Int
        requires k <= cap
        ensures result <= cap and result <= k
    {
        if opaque(k) > opaque(cap) {
            print("BADREQ $at put $k")
        }
        n = k
        return if k > 0 then k - 1 else k
    }
}
fun poke(o: Obj): Int {
    o.n = 0 - o.n
    o.raw = Raw(5, -5, [])
    return o.cap
}
fun asSpan(s: Span, at: Int) {
    if opaque(s.lo) > opaque(s.hi) {
        print("BAD $at Span ${s.lo} ${s.hi}")
    }
}
fun text(n: Int): String = "abcdefghijkl".take(clamp(n, 0, 12))
type Word = String where it.byteCount in 1..4
fun asWord(s: Word, at: Int) {
    let k = opaque(s.byteCount)
    if k < 1 or k > 4 {
        print("BAD $at Word $k")
    }
}
type Some = Map<Int, Int> where it.count > 1
fun asSome(m: Some, at: Int) {
    if opaque(m.count) <= 1 {
        print("BAD $at Some ${m.count}")
    }
}
"""
class G:
    def __init__(s,r): s.r=r; s.n=0; s.inl=0; s.objs=[]; s.scope=set(); s.asks=0; s.never=set(); s.cap=r.random()<.4
    def name(s,p): s.n+=1; return f'{p}{s.n}'
    def c(s): return s.r.choice([0,1,1,2,2,3,4,5,7,9,10,-1,-1,-2,-3,-5,-7])
    def e(s,sc,d=2):
        r=s.r; iv=sc['i']+sc['v']
        k=r.random()
        if d>0 and not s.inl and not s.cap and r.random()<.09 and (sc['v'] or sc['m']):
            s.asks+=1; at=s.asks; nv=at in s.never
            if sc['m'] and (not sc['v'] or r.random()<.35): m=r.choice(sc["m"]); return f'{"ql" if nv else "pl"}0(&{m}, {s.e(dict(sc,m=[q for q in sc["m"] if q!=m]),d-1)}, {at})'
            v=r.choice(sc["v"]); return f'{"q" if nv else "p"}{r.randrange(4)}(&{v}, {s.e(dict(sc,v=[q for q in sc["v"] if q!=v]),d-1)}, {at})'
        if d>0 and not s.inl and r.random()<.12:
            s.asks+=1; at=s.asks; f=r.randrange(6)
            return f'{"n" if at in s.never else "c"}{f}({s.e(sc,d-1)}, {s.e(sc,d-1)}, {at})'
        if d==0 or k<.35: return r.choice(iv) if iv and r.random()<.8 else (str(s.c()) if TY=='Int' else f'{TY}({s.c()})')
        if k<.6: return f'({s.e(sc,d-1)} {r.choice("+-")} {s.e(sc,d-1)})'
        if k<.66: return f'({s.e(sc,d-1)} * {s.c()})'
        if k<.76: return f'({s.e(sc,d-1)} {r.choice("/%")} {r.choice([2,3,4,5])})'
        if k<.79: return f'(-{s.e(sc,d-1)})'
        if k<.86 and (sc['l']+sc['m']): return r.choice(sc['l']+sc['m'])+'.count'
        if k<.89: return f'(if {s.cond(sc,1)} then {s.e(sc,d-1)} else {s.e(sc,d-1)})'
        if k<.91: return f'low({s.e(sc,d-1)})'
        if k<.93: return f'(maybe({s.e(sc,d-1)}) ?? {s.e(sc,d-1)})'
        if k<.95 and sc['v'] and not s.cap: return f'bump(&{r.choice(sc["v"])}, {s.c()})'
        if k<.96 and sc['m'] and not s.cap: return f'drop(&{r.choice(sc["m"])})'
        if k<.975: return f'{r.choice(["min","max"])}({s.e(sc,d-1)}, {s.e(sc,d-1)})'
        if k<.985: return f'Int(u8({r.choice(iv or ["3"])}))'
        if k<.99 and (sc['l']+sc['m']) and TY=='Int': return f'{r.choice(sc["l"]+sc["m"])}[{s.e(sc,d-1)}]'
        return f'Int(i8({r.choice(iv or ["3"])}))'
    def cond(s,sc,d=2):
        r=s.r;k=r.random();iv=sc['i']+sc['v']
        if d==0 or k<.5: return f'{s.e(sc,1)} {r.choice(["<","<=",">",">=","==","!="])} {s.e(sc,1)}'
        if k<.62: return f'({s.cond(sc,d-1)} and {s.cond(sc,d-1)})'
        if k<.74: return f'({s.cond(sc,d-1)} or {s.cond(sc,d-1)})'
        if k<.79: return f'not ({s.cond(sc,d-1)})'
        if k<.86:
            a=s.c(); return f'({s.e(sc,1)} in {a}..{r.choice(["","<"])}{a+r.randint(1,6)})'
        if k<.9: return f'({s.e(sc,1)} is {r.choice(["","not "])}{r.choice(CONDS)[0]})'
        if k<.93 and sc['v'] and not s.cap: return f'zero(&{r.choice(sc["v"])})'
        if k<.97 and sc['l']+sc['m']: return f'{r.choice(sc["l"]+sc["m"])}.{r.choice(["isEmpty"])}'
        return f'({r.choice(iv or ["3"])} is {s.pat1()})' if r.random()<.4 else f'{s.e(sc,1)} > 0'
    def pat(s):
        r=s.r;k=r.random();a=s.c()
        if k<.4: return str(a)
        if k<.8: return f'{a}..{r.choice(["","<"])}{a+r.randint(1,6)}'
        return f'{a} | {a+2} | {a+4}..{a+6}'
    def pat1(s):
        a=s.c(); return s.r.choice([str(a),f'{a}..{a+s.r.randint(1,6)}'])
    def arm(s,cov):
        r=s.r
        for _ in range(20):
            k=r.random();a=s.c();b=a+r.randint(1,6)
            if k<.4: t,q=str(a),{a}
            elif k<.8:
                o=r.choice(['','<']); t,q=f'{a}..{o}{b}',set(range(a,b+(o=='')))
            else: t,q=f'{a} | {a+2} | {a+4}..{a+6}',{a,a+2,a+4,a+5,a+6}
            if not(q&cov): return t,q
        return None,None
    def inn(s,sc):
        k=set(s.scope); o=s.obj(sc); s.scope=k; return o
    def obj(s,sc):
        at=s.asks+1; out=s.obj1(sc)
        if at not in s.never: return out
        new=[]
        for l in out:
            if re.search(rf', {at}\)$',l) and '(' in l:
                w=re.match(r'\s*',l)[0]; new.append(w+'fail("n")') if False else None
                new.append(w+'require(opaque(0) == 1, "n")')
                l=re.sub(r'(let \w+ = )\w+\.(grow|put)\(.*',r'\1opaque(0)',l); l=re.sub(r'as(Span|Word|Some)\(.*','print(0)',l)
            new.append(l)
        return new
    def obj1(s,sc):
        r=s.r; s.asks+=1; at=s.asks; O=s.objs; k=r.random(); E=lambda d=1:s.e(sc,d)
        if s.cap or TY!='Int': return s.ask(sc)
        have=[o for o in O if o[1] in s.scope]
        if not have or k<.3:
            t=r.choice('RROMS'); n=s.name('z')
            s.objs.append((t,n)); s.scope.add(n)
            return [{'R':f'var {n} = Raw({E()}, {E()}, [{E(0)}, {E(0)}])','O':f'let {n} = Obj({E(0)}, {E()}, Raw({E(0)}, {E(0)}, [{E(0)}]))','M':f'var {n}: Map<Int, Int> = [{E(0)}: 1, {E(0)}: 2]','S':f'var {n} = text({E()})'}[t]]
        t,n=r.choice(have); u=s.name('y'); oob=lambda idx,cnt,ex:[f'let {u} = {idx}',f'if opaque({u}) < 0 or opaque({u}) >= opaque({cnt}) {{',f'    print("OOB {at} ${u}")','}',f'let {u}z = {ex}[{u}]',f'print("PAST {at} ${u}")']
        ck=lambda c,oc,b:[f'if {c} {{']+s.ind(b)+['}']
        if t=='R':
            return r.choice([
              lambda:[f'{n}.lo = {E()}'],lambda:[f'{n}.hi += {s.c()}'],lambda:[f'{n}.flip()'],lambda:[f'{n}.push({E(0)})'],
              lambda:[f'let {u} = {n}.grow({E(0)}, {at})']+s.ask(dict(sc,i=sc['i']+[u,n+'.lo',n+'.hi'])),
              lambda:[f'if {n}.lo <= {n}.hi {{',f'    asSpan({n}, {at})','}'],lambda:[f'if {n}.lo < {E(0)} {{']+s.ind(s.inn(sc)+s.ask(dict(sc,i=[n+'.lo',n+'.hi'])))+['}'],
              lambda:ck(f'{n}.hi >= 0 and {n}.hi < {n}.xs.count','',s.inn(sc)+oob(f'{n}.hi',f'{n}.xs.count',f'{n}.xs')),
              lambda:oob(f'{n}.xs.count - {r.choice([1,1,2,0])}',f'{n}.xs.count',f'{n}.xs'),
              lambda:[f'{n} = {n}.copy(lo = {E()})'],lambda:[f'{n}.xs.removeLast()'],lambda:[f'{n}.xs = {r.choice(sc["l"]+sc["m"])}'],
              lambda:[f'if zero(&{n}.lo) {{']+s.ind(s.ask(dict(sc,i=[n+'.lo'])))+['}'],
              lambda:s.ask(dict(sc,i=[n+'.lo',n+'.hi',n+'.xs.count'],l=sc['l']+[n+'.xs']))])()
        if t=='O':
            return r.choice([
              lambda:[f'let {u} = {n}.put({E()}, {at})']+s.ask(dict(sc,i=sc['i']+[u,n+'.cap',n+'.n'])),
              lambda:[f'{n}.n = {E()}'],lambda:[f'let {u} = poke({n})']+s.ask(dict(sc,i=[u,n+'.n',n+'.cap',n+'.raw.lo'])),
              lambda:ck(f'{n}.n > 0','',[f'let {u}q = {n}',f'{u}q.n = {E(0)}']+s.ask(dict(sc,i=[n+'.n']))),
              lambda:ck(f'{n}.raw.xs.count > 0','',r.choice([[f'{n}.raw.xs.clear()'],[f'let {u}p = poke({n})'],[]])+[f'let {u}k = {n}.raw.xs']+oob('0',f'{u}k.count',f'{u}k')),
              lambda:ck(f'{E(0)} <= {n}.cap','',[f'let {u} = {n}.put({E(0)}, {at})']+s.ask(dict(sc,i=[u,n+'.cap'])))])()
        if t=='M':
            return r.choice([
              lambda:[f'{n}[{E()}] = {E(0)}'],lambda:[f'{n}.remove({E(0)})'],lambda:[f'{n}.clear()'],
              lambda:[f'if {n}.count > {r.choice([0,1,2])} {{']+s.ind(s.inn(sc)+[f'asSome({n}, {at})'])+['}'],
              lambda:s.ask(dict(sc,i=[n+'.count'])),lambda:oob(f'{n}.count - 1','xs.count','xs')])()
        return r.choice([
              lambda:[f'{n} += text({E(0)})'],lambda:[f'{n} = text({E()})'],
              lambda:[f'if {n}.byteCount {r.choice(["<","<=","!=",">"])} {r.choice([0,1,3,4,5])} {{']+s.ind(s.inn(sc)+[f'asWord({n}, {at})'])+['}'],
              lambda:s.ask(dict(sc,i=[n+'.byteCount'])),lambda:oob(f'{n}.byteCount','xs.count','xs')])()
    def ask(s,sc):
        r=s.r; s.asks+=1; at=s.asks
        if r.random()<.25 and sc['l']+sc['m']:
            t=r.choice(LC)[0]; x=r.choice(sc['l']+sc['m'])
        else: t=r.choice(CONDS)[0]; x=s.e(sc,r.choice([0,0,0,1,1,2]))
        return [f'{"is" if at in s.never else "as"}{t}({x}, {at})']
    def block(s,sc,d,loop,n=None,fn=True):
        r=s.r; sc={k:list(v) for k,v in sc.items()}; out=[]
        keep=set(s.scope)
        if not fn: s.scope=set()
        for _ in range(n or r.randint(1,4)):
            out+=s.stmt(sc,d,loop,fn)
        out+=s.ask(sc)
        s.scope=keep
        return out
    def probe(s,sc):
        r=s.r; s.asks+=1; at=s.asks; iv=sc['i']+sc['v']; ls=sc['l']+sc['m']; k=r.random()
        if k<.4 and ls:
            m=r.choice(ls); i=s.name('qq'); e=s.e(sc,r.choice([0,0,1,1]))
            return [f'let {i} = {e}',f'if opaque({i}) < 0 or opaque({i}) >= opaque({m}.count) {{',f'    print("OOB {at} ${i}")','}',
                    f'let {i}z = {m}[{"Wide("+i+")" if TY!="Int" else i}]' if r.random()<.6 or m not in sc['m'] else f'{m}[{"Wide("+i+")" if TY!="Int" else i}] = {i}',f'print("PAST {at} ${i}")']
        if k<.6:
            a,b=r.choice(iv),s.e(sc,r.choice([0,1])); i=s.name('qq'); op=r.choice('/%')
            return [f'let {i} = {b}',f'if opaque({i}) == 0 {{',f'    print("OOB {at} ${i}")','}',f'let {i}z = {a} {op} {i}',f'print("PAST {at} ${i}")']
        if k<.8 and TY=='i8':
            a,b=s.e(sc,0),s.e(sc,1); i=s.name('qq'); op=r.choice('+-*'); W='Wide'
            return [f'let {i} = {a}',f'let {i}b = {b}',f'if wide({i}) {op} wide({i}b) > 127 or wide({i}) {op} wide({i}b) < -128 {{',f'    print("OOB {at} ${i}")','}',f'let {i}z = {i} {op} {i}b',f'print("PAST {at} ${i}")']
        a,b=r.choice(iv),r.choice(iv+[str(s.c())]) ; c,d=r.choice(iv),str(s.c()); f=s.name('qq')
        if TY!='Int' and not b.isidentifier(): b=f'{TY}({b})'
        if TY!='Int': d=f'{TY}({d})'
        o1,o2=r.choice(['<','<=','==','!=','>','>=']),r.choice(['<','<=','==','!=','>','>=']); j=r.choice(['and','or'])
        return [f'var {f}: Bool = false',f'if ({a} {o1} {b} {j} {c} {o2} {d}) {{',f'    {f} = true','}',f'if opaqueBool({f}) != (opaque({a}) {o1} opaque({b}) {j} opaque({c}) {o2} opaque({d})) {{',f'    print("BAD {at} test")','}']
    def ind(s,l): return ['    '+x for x in l]
    def stmt(s,sc,d,loop,fn):
        st=s.r.getstate(); snap=(s.n,s.asks); so=(list(s.objs),set(s.scope)); cp={k:list(v) for k,v in sc.items()}
        out=s.stmt1(sc,d,loop,fn)
        if not s.inl and any(re.match(r'\s*(w\d+: (while|for)|for )',l) for l in out):
            s.r.setstate(st); s.n,s.asks=snap; s.objs,s.scope=so
            for k in cp: sc[k][:]=cp[k]
            s.inl=int(not LOOPS); out=s.stmt1(sc,d,loop,fn); s.inl=0
        return out
    def stmt1(s,sc,d,loop,fn):
        r=s.r;k=r.random();I=s.ind
        if k<.13: return s.ask(sc)
        if k<.2: return s.probe(sc)
        if OBJ and r.random()<.35: return s.obj(sc)
        if k<.27:
            e=s.e(sc);n=s.name('a'); sc['i'].append(n); return [f'let {n} = {e}']
        if k<.33:
            e=s.e(sc);n=s.name('v'); sc['v'].append(n); return [f'var {n} = {e}']
        if k<.37:
            n=s.name('m'); L=[f'var {n}: List<Int> = [{", ".join(s.e(sc,1) for _ in range(r.randint(0,3)))}]']
            if sc['l']+sc['m'] and not s.inl and r.random()<.4:
                s.asks+=1; at=s.asks
                L=[f'var {n} = {"ln" if at in s.never else "lc"}{r.randrange(6)}({r.choice(sc["l"]+sc["m"])}, {s.e(sc,1)}, {at})']
            elif sc['l']+sc['m'] and r.random()<.4: L=[f'var {n} = {r.choice(sc["l"]+sc["m"])}']
            sc['m'].append(n); return L
        if k<.47 and sc['v']:
            v=r.choice(sc['v']); q=r.random()
            if q<.5: return [f'{v} = {s.e(sc)}']
            if q<.9: return [f'{v} {r.choice(["+=","-=","+=","-=","*=","/=","%="])} {r.choice([1,1,2,3,5])}']
            w=r.choice(sc['v'])
            return [f'({v}, {w}) = ({s.e(sc,1)}, {s.e(sc,1)})'] if v!=w else [f'{v} += {s.e(sc,1)}']
        if k<.55 and sc['m']:
            m=r.choice(sc['m'])
            return [r.choice([f'{m}.add({s.e(sc,1)})']*3+[f'{m}.removeLast()',f'{m}.removeLast()',f'{m}.clear()',f'{m}.addAll([{s.e(sc,0)}])',f'{m}.sort()',f'{m}[{s.e(sc,1)}] = {s.e(sc,1)}' if TY=='Int' else f'{m}.sort()',f'{m}.swap(0, {s.e(sc,1)})',f'{m} = [{s.e(sc,1)}]',f'{m}.removeWhere {{ it > {s.e(dict(sc,v=[]),0)} }}'])]
        if k<.58: return [r.choice(['require','assert'])+f'({s.cond(sc)})']
        s.n+=1
        if d==0 or s.n>25: return s.ask(sc)
        if k<.72:
            out=[f'if {s.cond(sc)} {{']+I(s.block(sc,d-1,loop,None,fn))
            if r.random()<.25: out+=I([s.leave(loop,fn)])
            if r.random()<.5: out+=['} else {']+I(s.block(sc,d-1,loop,None,fn))+(I([s.leave(loop,fn)]) if r.random()<.2 else [])
            return out+['}']
        if k<.78:
            g=s.name('g'); lab=s.name('w'); 
            return [f'var {g}: Int = 0',f'{lab}: while {s.cond(sc)} {{']+I([f'{g} += 1',f'if {g} > {r.randint(2,6)} {{','    break','}']+s.block(sc,d-1,loop+[lab],None,fn))+['}']
        if k<.86:
            i=s.name('j'); lab=s.name('w'); q=r.random()
            if q<.75: h=f'{s.e(sc,1)}..{r.choice(["","<"])}{s.e(sc,1)}'
            elif sc['l']+sc['m']: h=r.choice(sc['l']+sc['m'])+r.choice([''])
            else: h=f'[{s.c()}, {s.c()}]' if TY=='Int' else f'[x, y]'
            g=s.name('g')
            return [f'var {g}: Int = 0',f'{lab}: for {i} in {h} {{']+I([f'{g} += 1',f'if {g} > 6 {{','    break','}']+s.block(dict(sc,i=sc['i']+[i]),d-1,loop+[lab],None,fn))+['}']
        if k<.92:
            out=[f'match {s.e(sc,1)} {{'];cov=set()
            for _ in range(r.randint(1,3)):
                p,q=s.arm(cov);sc2=sc
                if p is None: break
                if r.random()<.25: p=s.name('k'); sc2=dict(sc,i=sc['i']+[p]); g=f' if {s.cond(sc2,1)}'
                else: g=f' if {s.cond(sc,1)}' if r.random()<.3 else ''
                if not g: cov|=q
                out+=[f'    {p}{g} -> {{']+I(I(s.block(sc2,d-1,loop,None,fn)))+['    }']
            return out+['    else -> {']+I(I(s.block(sc,d-1,loop,None,fn)))+['    }','}']
        if k<.95:
            return [f'let {s.name("r")} = catchFailure {{']+I(s.block(s.lam(sc),d-1,[],None,False)+['1'])+['}']
        if k<.97:
            v=s.name('o'); return [f'let {v} = maybe({s.e(sc,1)})',f'if {v} != null and {s.cond(sc,1)} {{']+I(s.block(dict(sc,i=sc['i']+[v]),d-1,loop,None,fn))+['}']
        if k<.985:
            f=s.name('f'); return [f'fun {f}() {{']+I(s.block(s.lam(sc),d-1,[],None,False))+['}',f'{f}()']
        return [f'for {s.name("z")} in {"[1, 2]" if TY=="Int" else "[x, y]"}.map({{ q -> q + {s.e(dict(sc,v=[],m=[]),1)} }}) {{']+I(s.block(sc,d-1,loop+[''],None,fn))+['}']
    def lam(s,sc): return sc if s.cap else dict(sc,v=[],m=[])
    def leave(s,loop,fn):
        r=s.r;L=['fail("out")']
        if fn: L+=['return']*2
        if loop: L+=['break','continue']*3+([f'break {l}' for l in loop if l]+[f'continue {l}' for l in loop if l])
        return r.choice(L)
NF=14
def make(seed,never):
    out=HEAD; calls=[]
    for i in range(NF):
        r=random.Random(f'{seed}-{i}'); g=G(r); g.never=never.get(i,set())
        body=g.block({'i':['x','y'],'v':[],'l':['xs'],'m':[]},3,[],r.randint(3,7))
        out+=f'fun t{i}(x: Int, y: Int, xs: List<Int>) {{\n    print("t{i}")\n'+'\n'.join('    '+l for l in body)+'\n}\n'
    out+='fun main() {\n    for x in [0, 1, -1, 5, -4, 8, 2] {\n        for y in [0, 2, -3, 7] {\n            for k in 0..3 {\n                let all: List<List<Int>> = [[], [1], [4, 2], [3, 0, 9, -1]]\n                let xs = all[k]\n'
    for i in range(NF): out+=f'                run {{ t{i}({"x, y" if TY=="Int" else TY+"(x), "+TY+"(y)"}, xs) }}\n'
    return out+'            }\n        }\n    }\n}\nfun run(f: () -> Unit) {\n    match catchFailure(f) {\n        Ok(_) -> print("done")\n        Err(e) -> print("failed ${e.message}")\n    }\n}\n'
def typed(src):
    if TY=='Int': return src.replace('toWide','toInt').replace('Wide','Int')
    out=[]
    for l in src.split('\n'):
        if '{ it > ' in l: l=re.sub(r'\w+\.removeWhere.*','print(0)',l)
        l=re.sub(r'\bInt\b',TY,l); l=l.replace('at: '+TY,'at: Int').replace('() -> Int','() -> '+TY)
        clause=re.match(r'\s*(requires|ensures|type) ',l)
        if not clause: l=re.sub(r'\b(\w+)\.count\b',TY+r'(\1.count)',l)
        l=l.replace('"$n".toInt() ?? 99999',TY+'("$n".toInt() ?? 99)')
        l=re.sub(r'\b(\w+)\.swap\(0, .*',r'print(1)',l)
        out.append(l)
    return '\n'.join(out).replace('toWide','toInt').replace('Wide','Int')
def sh(c,t):
    try: p=subprocess.run(c,capture_output=True,text=True,env=env,timeout=t,errors='replace'); return p.returncode,p.stdout,p.stderr
    except subprocess.TimeoutExpired: return 'timeout','',''
def build(exe,f,o,rel=False): return sh([exe,'build',f,'-o',o]+(['--release'] if rel else []),200)
def go(seed,modes):
    never={}; f=f'{W}/{FZ}/s{seed}.dovy'; o=f[:-5]+'.bin'
    for _ in range(60):
        src=typed(make(seed,never)); open(f,'w').write(src); c,_o,e=build(DOVY,f,o)
        if c==0: break
        ls=src.split('\n'); hit=False; seen=set()
        for m in sorted(re.finditer(r'error: ([^\n]*)\n\s*--> [^\n]*:(\d+):(\d+)',e),key=lambda m:(int(m[2]),-int(m[3]))):
            ln=int(m[2])-1
            j=ln
            while j>0 and not ls[j].startswith('fun '): j-=1
            if 'never holds here' in e:
                if 'never holds here' not in m[1] or j in seen: continue
                seen.add(j)
            if 'never holds here' in m[1]:
                t=ls[ln][int(m[3])-1:]; dp=0
                for q,ch in enumerate(t):
                    dp+=(ch=='(')-(ch==')')
                    if ch==')' and dp==0: break
                a=int(re.search(r', (\d+)\)$',t[:q+1])[1]); j=ln
                while not ls[j].startswith('fun t'): j-=1
                never.setdefault(int(re.match(r'fun t(\d+)',ls[j])[1]),set()).add(a); hit=True
            elif 'is never' in m[1] and 'never holds here' not in e:
                j=ln
                while not ls[j].startswith('fun t'): j-=1
                a=int(re.search(r', (\d+)\)\s*$',ls[ln])[1]); i=int(re.match(r'fun t(\d+)',ls[j])[1]); never.setdefault(i,set()).add(a); hit=True
        if not hit: return ('BUILD',e[:600])
    else: return ('LOOP','')
    c,x,e=sh([o],20); res=[]
    bad=set(re.findall(r'(?:BADREQ|BAD|NEVER) .*',x)) | {'UNCHECKED '+m for m in re.findall(r'OOB (\d+ -?\d+)\nPAST \1\n',x)}
    if bad or c!=0: 
        res.append(('BAD',c,sorted(bad)[:5],e[-300:]))
    if any(m[0].endswith('dovyc') for m in modes):
        a=sh([DOVY,'check',f,'--facts'],60); b=sh([DOVYC,'check',f,'--facts'],60)
        if a!=b: res.append(('DIFFFACTS',[(p,q) for p,q in zip((a[1]+a[2]).split('\n'),(b[1]+b[2]).split('\n')) if p!=q][:3]))
    for exe,rel in modes:
        o2=o+('r' if rel else 'c')
        c2,_x,e2=build(exe,f,o2,rel)
        if c2!=0: res.append(('DIFFBUILD',exe,rel,e2[:500])); continue
        c3,x3,e3=sh([o2],20)
        if (c3,x3)!=(c,x): res.append(('DIFFRUN',exe,rel,c3,e3[-300:]))
        os.remove(o2)
    os.path.exists(o) and os.remove(o)
    if not res: os.remove(f)
    return res
if __name__=='__main__':
    os.makedirs(W+'/'+FZ,exist_ok=True); a,n=int(sys.argv[1]),int(sys.argv[2]); modes=[]
    for m in sys.argv[3:]:
        modes.append({'rel':(DOVY,True),'dovyc':(DOVYC,False),'dovycrel':(DOVYC,True)}[m])
    ok=0
    for s in range(a,a+n):
        r=go(s,modes)
        if r: print('SEED',s,r,flush=True)
        else: ok+=1
    print('ok',ok,'of',n)
