#!/usr/bin/env python3
# stops.py SEED COUNT: random loops with no bound inside a `timeout` or a task,
# and what 11.4 asks of the lint `unresponsive-cancellation`, computed here by
# going through the paths: a warning where one goes from a turn to the next and
# meets no cancellation point. MISSING and EXTRA are the differences.
# Settings: DOVY, DOVYC (compared where it is set), RUNTIME, WORK.
import random,sys,subprocess,os,re
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOVY=os.environ.get('DOVY',R+'/target/release/dovy'); DOVYC=os.environ.get('DOVYC'); W=os.environ.get('WORK','/tmp/stops'); os.makedirs(W,exist_ok=True)
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src',DOVY_RUNTIME_DIR=os.environ.get('RUNTIME',''),DOVY_VERIFY_MIR='0')
HEAD='''fun ask(n: Int): Bool = "$n".byteCount > 1
fun num(n: Int): Int = "$n".byteCount
fun quick(n: Int): Int = n * 3 % 7
fun some(n: Int) {
    if ask(n) {
        sleep(1ms)
    }
}
fun always(n: Int) {
    if ask(n) {
        sleep(1ms)
    } else {
        checkCancelled()
    }
}
fun early(n: Int): Int {
    if ask(n) {
        return 1
    }
    checkCancelled()
    return 2
}
fun late(n: Int): Int {
    checkCancelled()
    if ask(n) {
        return 1
    }
    return quick(n)
}
fun looped(n: Int) {
    for i in 0..<n {
        checkCancelled()
    }
}
fun forever(n: Int): Int {
    while true {
        checkCancelled()
        if ask(n) {
            return n
        }
    }
}
fun result(n: Int): Result<Int> = if ask(n) { Ok(late(n)) } else { Ok(late(n + 1)) }
fun half(n: Int): Result<Int> = if ask(n) { Ok(n) } else { Ok(late(n + 1)) }
'''
YES=['checkCancelled()','sleep(1ms)','always(k)','k += late(k)','k += forever(k)','k += result(k).ok() ?? 0','k += await async { quick(1) }','k += c.receive() ?? 0','k += (if ask(k) then late(k) else forever(k))']
NO=['k += quick(k)','some(k)','k += early(k)','looped(k)','k += half(k).ok() ?? 0','k += (if ask(k) then late(k) else 1)','if ask(k) and late(k) > 1 { k += 1 }','c.trySend(k)']
class G:
    def __init__(s,r): s.r=r; s.out=[]; s.want=set(); s.k=0
    def line(s,t,d): s.out.append('    '*d+t); return len(s.out)
    def block(s,st,d,depth,loops):
        for _ in range(s.r.randint(1,3)):
            if st is None: break
            st=s.stmt(st,d,depth,loops)
        return st
    def stmt(s,st,d,depth,loops):
        r=s.r; s.k+=1; n=s.k; q=r.random(); j=lambda a,b: b if a is None else a if b is None else a|b
        if q<.22: s.line(r.choice(YES),d); return frozenset()
        if q<.42 or not depth and q<.75:
            t=r.choice(NO)
            for l in t.replace(' { ',' {\n    ').replace(' }','\n}').split('\n') if t.startswith('if') else [t]: s.line(l,d)
            return st
        if q<.52 and loops or not depth:
            w=r.choice(['break','break','continue','return']) if loops else 'return'; s.line(w,d) if w!='return' else s.line('return k',d)
            if w!='return': loops[-1][w]=j(loops[-1][w],st)
            return None
        if q<.74:
            s.line(f'if ask({n}) {{',d); a=s.block(st,d+1,depth-1,loops); b=st
            if r.random()<.5: s.line('} else {',d); b=s.block(st,d+1,depth-1,loops)
            s.line('}',d); return j(a,b)
        if q<.8:
            s.line(f'match num({n}) {{',d); o=None
            for p in ('1','2','_'): s.line(p+' -> {',d+1); o=j(o,s.block(st,d+2,depth-1,loops)); s.line('}',d+1)
            s.line('}',d); return o
        kind=r.choice(['while true {','while true {','while on {',f'for i{n} in 0..<num(3) {{']); at=s.line(kind,d); keep=(len(s.out),s.k); seed=r.random(); top=st; w0=set(s.want)
        while True:
            s.r=random.Random(seed); del s.out[keep[0]:]; s.k=keep[1]; s.want=set(w0); l={'break':None,'continue':None}
            s.line('on = ask(k)',d+1) if kind=='while on {' else None; e=s.block(top|{at},d+1,depth-1,loops+[l])
            b=j(e,l['continue']); new=top if b is None else top|(b-{at})
            if new==top: break
            top=new
        s.r=random.Random(seed+1); s.line('}',d)
        if b is not None and at in b and not kind.startswith('for'): s.want.add(at)
        out=l['break'] if kind=='while true {' else j(top,l['break']); return None if out is None else out-{at}
def gen(seed):
    g=G(None); g.out=HEAD.split('\n')[:-1]
    for i in range(12):
        g.r=random.Random(f'{seed}-{i}'); g.line(f'pub fun f{i}(c: Channel<Int>, z: Int): Int? {{',0); t=g.r.random()<.6; g.line('return timeout(1s) {' if t else 'let h = async {',1); g.line('go%d(c, z)'%i if 0 else 'var k = z',2); g.line('var on = true',2)
        # `return` would leave the function: the loops of a lambda end by `break`.
        n=len(g.out); seedr=g.r.random(); g.r=random.Random(seedr); e=g.block(frozenset(),2,4,[])
        for x in range(n,len(g.out)): g.out[x]=g.out[x].replace('return k','fail("x")')
        if e is not None: g.line('k',2)
        else: g.line('k',2)
        g.line('}',1)
        if not t: g.line('return await h',1)
        g.line('}',0)
    g.line('fun main() {}',0); return '\n'.join(g.out)+'\n',g.want
def ask(exe,f):
    p=subprocess.run([exe,'check',f],capture_output=True,text=True,env=env,timeout=100); t=p.stdout+p.stderr
    return {int(m[1]) for m in re.finditer(r'warning: unresponsive-cancellation[^\n]*\n\s*--> [^\n]*?:(\d+):\d+',t)},re.findall(r'error: ([^\n]*)\n\s*--> [^\n]*?:(\d+):',t),t
def go(seed):
    src,want=gen(seed); f=f'{W}/s{seed}.dovy'; open(f,'w').write(src); got,err,t=ask(DOVY,f); L=src.split('\n')
    if err: return ('CHECK',[(m,l,L[int(l)-1].strip()) for m,l in err[:3]])
    if DOVYC and ask(DOVYC,f)[2]!=t: return ('DIFFERS',)
    if got!=want: return ('MISSING',sorted(want-got)[:4],'EXTRA',sorted(got-want)[:4])
    os.remove(f); return len(want)
if __name__=='__main__':
    a,n=int(sys.argv[1]),int(sys.argv[2]); ok=cl=0
    for s in range(a,a+n):
        b=go(s)
        if isinstance(b,int): ok+=1; cl+=b
        else: print('SEED',s,b,flush=True)
    print('ok',ok,'of',n,'warnings asked',cl)
