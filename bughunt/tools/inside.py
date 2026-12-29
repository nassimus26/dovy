#!/usr/bin/env python3
# inside.py SEED COUNT: random types that hold a `Port` (1 to 65535) inside lists,
# maps, tuples, nullable values, classes and values, and random statements that put
# any number in them: by an assignment, a method, a copy of a wider type, `inout`, a
# generic function, a lambda, a channel, a task. A statement that the compiler
# refuses is taken out; the others run, and may fail. No `Port` read afterwards may
# be out of its range (32.2, 32.11). FULL=1: a list that is never empty in place of
# the number. Settings: DOVY, DOVYC, RUNTIME, WORK.
import random,sys,subprocess,os,re
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOVY=os.environ.get('DOVY',R+'/target/release/dovy'); DOVYC=os.environ.get('DOVYC'); W=os.environ.get('WORK','/tmp/inside'); os.makedirs(W,exist_ok=True)
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src',DOVY_RUNTIME_DIR=os.environ.get('RUNTIME',''),DOVY_VERIFY_MIR='0')
HEAD='''type Port = Int where it in 1..65535
class Box<T>(pub var v: T)
value Val<T>(v: T, n: Int)
pub fun look(n: Int, at: Int) {
    if n < 1 or n > 65535 {
        print("BAD $n at $at")
    }
}
pub fun any(k: Int): Int {
    let all = [0, -5, 7, 70000, 65535, 1]
    return all[k % 6]
}
pub fun put<T>(to: inout T, x: T) {
    to = x
}
pub fun zero(to: inout Int) {
    to = 0
}
pub fun same<T>(x: T): T = x
pub fun into<T>(b: Box<T>, x: T) {
    b.v = x
}
pub fun swap<T>(a: inout T, b: inout T) {
    let c = a
    a = b
    b = c
}
pub fun fill<T>(xs: inout List<T>, x: T) {
    xs.add(x)
}
pub fun each<T>(xs: List<T>, f: (T) -> T): List<T> = xs.map { f(it) }
'''
FULL=os.environ.get('FULL')
if FULL:
    HEAD=HEAD[:HEAD.index('pub fun zero')].replace('type Port = Int where it in 1..65535','type Port = List<Int> where it.count > 0').replace('n: Int, at','n: List<Int>, at').replace('n < 1 or n > 65535','n.count < 1').replace('): Int {\n    let all = [0, -5, 7, 70000, 65535, 1]','): List<Int> {\n    let all: List<List<Int>> = [[], [1], [1, 2], []]').replace('k % 6','k % 4')+'pub fun zero(to: inout List<Int>) {\n    to = []\n}\npub fun lose(to: inout Port) {\n    if to.count > 1 {\n        to.removeLast()\n    }\n    to = any(to.count)\n}\n'+HEAD[HEAD.index('pub fun same'):]
def wide(t): return t.replace('Port','List<Int>' if FULL else 'Int')
def ty(r,d):
    if d==0 or r.random()<.15: return 'Port'
    k=r.choice(['List','List','Map','null','tup','Box','Val']); a=ty(r,d-1)
    if k=='null' and a.endswith('?'): k='List'
    return {'List':f'List<{a}>','Map':f'Map<String, {a}>','null':a+'?','tup':f'({a}, {ty(r,d-1)})','Box':f'Box<{a}>','Val':f'Val<{a}>'}[k]
def split(t):
    if t=='Port' or t==('List<Int>' if FULL else 'Int'): return ('num',)
    if t.endswith('?'): return ('null',t[:-1])
    if t[0]=='(':
        d=0
        for i,c in enumerate(t):
            if c in '(<': d+=1
            if c in ')>': d-=1
            if c==',' and d==1: return ('tup',t[1:i],t[i+2:-1])
    h=t[:t.index('<')]; i=t[t.index('<')+1:-1]
    return (h,i[8:] if h=='Map' else i)
def lit(r,t,num):
    k=split(t)
    if k[0]=='num': return num()
    if k[0]=='null': return lit(r,k[1],num)
    if k[0]=='tup': return f'({lit(r,k[1],num)}, {lit(r,k[2],num)})'
    if k[0]=='List': return '['+', '.join(lit(r,k[1],num) for _ in range(2))+']'
    if k[0]=='Map': return '["a": '+lit(r,k[1],num)+']'
    if k[0]=='Box': return f'Box<{k[1]}>({lit(r,k[1],num)})'
    return f'Val<{k[1]}>({lit(r,k[1],num)}, 1)'
def walk(t,e,at,p,o,n=0):
    # Lines that look at every number of `e`.
    k=split(t); v=f'w{n}'
    if k[0]=='num': o.append(p+f'look({e}, {at})')
    elif k[0]=='null': o+=[p+f'let {v} = {e}',p+f'if {v} != null {{']; walk(k[1],v,at,p+'    ',o,n+1); o.append(p+'}')
    elif k[0]=='tup': walk(k[1],e+'.0',at,p,o,n+1); walk(k[2],e+'.1',at,p,o,n+1)
    elif k[0]=='List': o.append(p+f'for {v} in {e} {{'); walk(k[1],v,at,p+'    ',o,n+1); o.append(p+'}')
    elif k[0]=='Map': o.append(p+f'for (_, {v}) in {e}.entries {{'); walk(k[1],v,at,p+'    ',o,n+1); o.append(p+'}')
    else: walk(k[1],e+'.v',at,p,o,n+1)
def places(t,e,d=0):
    # Places inside `e`, with their types; those behind a null are left out.
    o=[(e,t)]; k=split(t)
    if k[0]=='List': o+=places(k[1],e+'[0]',d+1)
    if k[0]=='tup': o+=places(k[1],e+'.0',d+1)+places(k[2],e+'.1',d+1)
    if k[0] in('Box','Val'): o+=places(k[1],e+'.v',d+1)
    if k[0]=='Map': o+=[(e+'["a"]',k[1])]
    return o
def gen(seed):
    r=random.Random(seed); fs=[]
    for i in range(5):
        t=ty(r,3); num=lambda: '[1, 2]' if FULL else str(r.randint(1,9)); raw=lambda: f'any({r.randint(0,99)})'
        mix=lambda: r.choice([num,num,raw])()
        L=[]; n=[0]
        for _ in range(12):
            n[0]+=1; j=f'n{n[0]}'; e,p=r.choice(places(t,'x')); k=split(p); w=wide(p); bad=lit(r,p,mix); wb=lit(r,w,mix)
            c=[[f'{e} = {bad}'],[f'{e} = {wb}'],[f'let {j}: {w} = {wb}',f'{e} = {j}'],[f'var {j}: {w} = {e}',f'{j} = {wb}',f'{e} = {j}'],[f'put(&{e}, {wb})'],[f'let {j}: {w} = {wb}',f'put(&{e}, {j})'],[f'put<{w}>(&{e}, {wb})'],
               [f'var {j}: {w} = {wb}',f'swap(&{e}, &{j})'],[f'let {j}: Box<{w}> = Box({e})',f'{j}.v = {wb}',f'{e} = {j}.v'],[f'let {j} = Box({e})',f'{j}.v = {wb}',f'{e} = {j}.v'],[f'let {j} = Box<{p}>({e})',f'{j}.v = {wb}',f'{e} = {j}.v'],[f'let {j} = Box<{p}>({e})',f'into({j}, {wb})',f'{e} = {j}.v'],
               [f'let {j}: ({p}) -> {p} = {{ {wb} }}' if 0 else f'let {j}: () -> {w} = {{ -> {wb} }}',f'{e} = {j}()'],[f'let {j}: () -> {p} = {{ -> {wb} }}',f'{e} = {j}()'],[f'let {j}: ({w}) -> {w} = {{ it }}',f'{e} = {j}({wb})'],
               [f'let {j} = Channel<{p}>(1)',f'{j}.send({wb})',f'{e} = {j}.receive() ?? {bad}'],[f'let {j}: {w}? = {wb}',f'{e} = {j} ?? {bad}'],[f'let {j} = match any({r.randint(0,9)}) {{',f'    0 -> {wb}',f'    else -> {bad}','}',f'{e} = {j}'],[f'{e} = same({wb})'],[f'{e} = same<{p}>({wb})'],
               [f'let {j} = catchFailure<{w}> {{ {wb} }}',f'{e} = {j}.orFail("no")'],[f'if any({r.randint(0,9)}) > 0 {{',f'    {e} = {wb}','}'],[f'let ({j}, {j}b) = ({wb}, 1)',f'{e} = {j}'],[f'let {j}: List<{w}> = [{e}, {wb}]',f'{e} = {j}[1]'],[f'let {j}: Box<{w}> = Box<{p}>({e})',f'{j}.v = {wb}']]
            if k[0]=='num' and FULL: c+=[[f'zero(&{e})'],[f'lose(&{e})'],[f'{e}.removeLast()'],[f'{e}.clear()'],[f'_ = {e}.removeAt(0)'],[f'{e}.removeWhere {{ it > {r.randint(0,2)} }}'],[f'if {e}.count > 1 {{',f'    {e}.removeLast()','}'],[f'while {e}.count > 1 {{',f'    {e}.removeLast()','}'],[f'if {e}.count > 1 {{',f'    {e}.removeLast()',f'    {e}.removeLast()','}'],[f'{e} = {e}.filter {{ it > 1 }}'],[f'{e} = {e}.drop(1)'],[f'let {j} = {raw()}',f'if {j}.count > 0 {{',f'    {e} = {j}','}'],[f'{e} = {raw()} as? Port ?? [3]'],[f'for q in {e} {{',f'    {e} = {raw()}','}'],[f'{e}.retain {{ it > 5 }}']]*2
            elif k[0]=='num': c+=[[f'zero(&{e})'],[f'{e} += {raw()}'],[f'{e} -= 70000'],[f'let {j} = {raw()}',f'if {j} is Port {{',f'    {e} = {j}','}'],[f'let {j} = {raw()}',f'if {j} >= 0 {{',f'    {e} = {j}','}'],[f'{e} = Port({raw()})'],[f'{e} = {raw()} as? Port ?? 3']]*2
            if k[0]=='List':
                a=lit(r,wide(k[1]),mix)
                c+=[[f'{e}.add({a})'],[f'{e}.insert(0, {a})'],[f'{e}.addAll([{a}])'],[f'fill(&{e}, {a})'],[f'fill<{wide(k[1])}>(&{e}, {a})'],[f'{e} = {e}.map {{ {a} }}'],[f'{e} = each({e}) {{ {a} }}'],[f'var {j}: {w} = {e}',f'{j}.add({a})',f'{e} = {j}'],[f'{e} = [{a}, {a}].filter {{ any(1) < 9 }}'],[f'for {j} in {e} {{',f'    var {j}c: {wide(k[1])} = {j}',f'    {j}c = {a}',f'    {e} = [{j}c]','}'],[f'{e}.sortBy {{ 1 }}'],[f'{e}[1] = {a}'],[f'let {j} = {e}.parMap {{ {a} }}',f'{e} = {j}'],[f'{e}.replaceAll {{ {a} }}']]*2
            if k[0]=='Map':
                a=lit(r,wide(k[1]),mix)
                c+=[[f'{e}["b"] = {a}'],[f'{e}.update("a") {{ {a} }}'],[f'_ = {e}.getOrPut("c") {{ {a} }}'],[f'var {j}: {w} = {e}',f'{j}["a"] = {a}',f'{e} = {j}'],[f'{e} = {e}.mapValues {{ {a} }}']]*3
            L.append(r.choice(c))
        fs.append([t,lit(r,t,num),L])
    return fs
def text(fs,skip):
    o=HEAD; at={}
    for i,(t,x,L) in enumerate(fs):
        o+=f'pub fun f{i}() {{\n    var x: {t} = {x}\n'
        for q,s in enumerate(L):
            if (i,q) in skip: continue
            a=o.count('\n')+1; o+='    _ = catchFailure<Unit> {\n'+''.join('        '+l+'\n' for l in s)+'    }\n'
            for y in range(a,o.count('\n')+1): at[y]=(i,q)
            w=[]; walk(t,'x',i*100+q,'    ',w); o+='    if true {\n'+''.join('    '+l+'\n' for l in w)+'    }\n'
        o+='}\n'
    return o+'fun main() {\n'+''.join(f'    f{i}()\n' for i in range(len(fs)))+'    print("end")\n}\n',at
def sh(c,t=100):
    try: p=subprocess.run(c,capture_output=True,text=True,env=env,timeout=t,errors='replace'); return p.returncode,p.stdout,p.stderr
    except subprocess.TimeoutExpired: return 'timeout','',''
def refused(exe,fs,f):
    skip=set()
    for _ in range(12):
        t,at=text(fs,skip); open(f,'w').write(t); c,x,e=sh([exe,'check',f])
        hit={at.get(int(m[1])) for m in re.finditer(r'^error[^\n]*\n *--> [^\n]*?:(\d+):',e,re.M)}
        if c==0: return skip,at,None
        if None in hit or not hit: return skip,at,e[:900]
        skip|=hit
    return skip,at,'TOO MANY'
def go(seed):
    fs=gen(seed); f=f'{W}/i{seed}.dovy'; o=f[:-5]; bad=[]; a=refused(DOVY,fs,f)
    if a[2]: return ('ERR',a[2]),0
    if DOVYC:
        b=refused(DOVYC,fs,o+'c.dovy')
        if b[0]!=a[0]: bad.append(('REFUSED DIFFER',sorted(a[0]^b[0]),b[2]))
    refused(DOVY,fs,f); outs=[]
    for exe in [DOVY]+([DOVYC] if DOVYC else []):
        for rel in ([],['--release']):
            c,x,e=sh([exe,'build',f,'-o',o]+rel)
            if c!=0: bad.append(('BUILD',os.path.basename(exe),e[:400])); continue
            c,x,e=sh([o],30); outs.append(x)
            if 'BAD' in x or c!=0 or not x.endswith('end\n'): bad.append(('RUN',os.path.basename(exe),rel,c,x[:300],e[-200:]))
    if len(set(outs))>1: bad.append(('OUTPUTS DIFFER',))
    if not bad:
        for z in (f,o,o+'c.dovy'):
            if os.path.exists(z): os.remove(z)
    return bad,sum(len(L) for _,_,L in fs)-len(a[0])
if __name__=='__main__':
    a,n=int(sys.argv[1]),int(sys.argv[2]); ok=k=0
    for s in range(a,a+n):
        b,c=go(s); k+=c
        if b: print('SEED',s,b,flush=True)
        else: ok+=1
    print('ok',ok,'of',n,'statements accepted',k)
