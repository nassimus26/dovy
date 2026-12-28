#!/usr/bin/env python3
# live.py SEED COUNT: random functions that close, finish, replace and use an
# object, and what 33.2 asks of each use of a `@Live` method, computed here by
# going through the paths: an error where it is finished on every path that
# arrives, `maybe-finished` where it is on some. MISSING, EXTRA and WRONG are
# the differences. Settings: DOVY, DOVYC (compared where it is set), RUNTIME, WORK.
import random,sys,subprocess,os,re
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOVY=os.environ.get('DOVY',R+'/target/release/dovy'); DOVYC=os.environ.get('DOVYC'); W=os.environ.get('WORK','/tmp/live'); os.makedirs(W,exist_ok=True)
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src',DOVY_RUNTIME_DIR=os.environ.get('RUNTIME',''),DOVY_VERIFY_MIR='0')
HEAD='''class Doc : Closeable {
    @Live
    pub fun read(): Int = 1
    pub fun path(): Int = 2
    @Consumes
    pub fun drop() {}
    @Consumes
    pub fun finish(): Result<Int> = Ok(1)
    pub fun close() {}
}
fun other(): Doc = Doc()
fun reopen(d: inout Doc) {
    d = Doc()
}
fun shuts(d: Doc) {
    d.close()
}
fun ask(n: Int): Bool = "$n".byteCount > 1
fun num(n: Int): Int = "$n".byteCount
fun apply(f: () -> Unit) {
    f()
}
'''
class G:
    # A state is a map from names to the set of what they may be: L live, F finished.
    def __init__(s,r): s.r=r; s.out=[]; s.want={}; s.k=0
    def line(s,t,d): s.out.append('    '*d+t); return len(s.out)
    def use(s,st,n,ln):
        if st is None: return
        w={'F':'E','L':None}.get(''.join(sorted(st[n])),'W')
        s.want[ln]=max(s.want.get(ln) or '',w or '',key=lambda x:{'':0,'W':1,'E':2}[x]) or None
    def join(s,a,b):
        if a is None: return b
        if b is None: return a
        return {n:a[n]|b[n] for n in a if n in b}
    def block(s,st,d,depth,loop):
        names=set(st) if st else set()
        for _ in range(s.r.randint(1,4)):
            if st is None: break
            st=s.stmt(st,d,depth,loop)
        return None if st is None else {n:v for n,v in st.items() if n in names}
    def stmt(s,st,d,depth,loop):
        r=s.r; n=r.choice(sorted(st)); s.k+=1; j=f'n{s.k}'; q=r.random(); st=dict(st)
        if q<.3: s.use(st,n,s.line(r.choice([f'_ = {n}.read()',f'k += {n}.read()',f'if {n}.read() > 5 {{ k += 1 }}']) if 0 else f'k += {n}.read()',d)); return st
        if q<.45: s.line(r.choice([f'{n}.close()',f'{n}.drop()',f'k += {n}.finish()?']),d); st[n]={'F'}; return st
        if q<.5: s.line(f'{n} = other()',d); st[n]={'L'}; return st
        if q<.54: s.line(f'reopen(&{n})',d); st[n]={'L'}; return st
        if q<.57: s.line(r.choice([f'k += {n}.path()',f'shuts({n})',f'_ = {n}.finish()',f'apply {{ k += 1 }}' if 0 else f'k += {n}.path()']),d); return st
        if q<.6: s.line(f'var {j} = other()',d); st[j]={'L'}; return st
        if q<.63:
            m=r.choice(sorted(st)); s.line(f'var {j} = {m}',d); st[j]={'L'}; return st
        if q<.66 and depth:
            s.line(f'match {n}.finish() {{',d); s.line('Ok(_) -> {',d+1); a=s.block(dict(st),d+2,depth-1,loop); s.line('}',d+1); s.line('Err(_) -> {',d+1); b=s.block(dict(st),d+2,depth-1,loop); s.line('}',d+1); s.line('}',d); return s.join(a,b)
        if q<.72 and loop is not None:
            w=r.choice(['break','continue','return']); s.line(w if w!='return' else 'return Ok(k)',d)
            if w!='return': loop[w]=s.join(loop[w],st)
            return None
        if q<.74: s.line('return Ok(k)',d); return None
        if not depth: return st
        if q<.88:
            s.line(f'if ask({s.k}) {{',d); a=s.block(dict(st),d+1,depth-1,loop); b=dict(st)
            if r.random()<.5: s.line('} else {',d); b=s.block(dict(st),d+1,depth-1,loop)
            s.line('}',d); return s.join(a,b)
        if q<.92:
            s.line(f'match num({s.k}) {{',d); o=None
            for p in ('1','2','_'): s.line(p+' -> {',d+1); o=s.join(o,s.block(dict(st),d+2,depth-1,loop)); s.line('}',d+1)
            s.line('}',d); return o
        # A loop: its body is read until what is known at its top is the same.
        w=r.choice(['while ask(%d) {','for x%d in 0..<num(3) {','while true {']); s.line(w%s.k if '%' in w else w,d); seed=r.random(); keep=(len(s.out),s.k); top=st; at=dict(s.want)
        while True:
            s.r=random.Random(seed); del s.out[keep[0]:]; s.k=keep[1]; l={'break':None,'continue':None}; s.want=dict(at); e=s.block(dict(top),d+1,depth-1,l); new=s.join(top,s.join(e,l['continue']))
            if new==top: break
            top=new
        s.r=random.Random(seed+1); s.line('}',d); return l['break'] if 'true' in w else s.join(top,l['break'])
def gen(seed):
    r=random.Random(seed); g=G(r); g.out=HEAD.split('\n')[:-1]
    for i in range(14):
        g.r=random.Random(f'{seed}-{i}'); g.line(f'pub fun f{i}(p: Doc): Result<Int> {{',0); g.line('var k = 0',1); g.line('var a = other()',1); g.line('var b = p',1)
        e=g.block({'a':{'L'},'b':{'L'}},1,3,None)
        g.line('return Ok(k)',1) if e is not None else None; g.line('}',0)
    g.line('fun main() {}',0); return '\n'.join(g.out)+'\n',g.want
def ask(exe,f):
    p=subprocess.run([exe,'check',f],capture_output=True,text=True,env=env,timeout=100); t=p.stdout+p.stderr; got={}; rest=[]
    for m in re.finditer(r'^(error|warning): ([^\n]*)\n\s*--> [^\n]*?:(\d+):\d+',t,re.M):
        if 'needs a live' in m[2]: got[int(m[3])]='E' if m[1]=='error' else 'W'
        elif m[1]=='error': rest.append((m[2],int(m[3])))
    return got,rest,t
def go(seed):
    src,want=gen(seed); f=f'{W}/l{seed}.dovy'; open(f,'w').write(src); got,rest,t=ask(DOVY,f); L=src.split('\n')
    if rest: return ('CHECK',rest[:3],L[rest[0][1]-1])
    if DOVYC and ask(DOVYC,f)[2]!=t: return ('DIFFERS',)
    # A warning is given only in a program without errors.
    if 'E' in got.values() or 'E' in want.values():
        a={l for l,w in want.items() if w=='E'}; b={l for l,w in got.items() if w=='E'}
        if a!=b: return ('ERRORS','MISSING',sorted(a-b)[:4],'EXTRA',sorted(b-a)[:4])
        for l in sorted(a): L[l-1]=re.sub(r'\w+\.read\(\)','0',L[l-1])
        open(f,'w').write('\n'.join(L)); got,rest,t=ask(DOVY,f)
    a={l for l,w in want.items() if w=='W'}; b=set(got)
    if a!=b: return ('WARNINGS','MISSING',sorted(a-b)[:4],'EXTRA',sorted(b-a)[:4])
    os.remove(f); return len([w for w in want.values() if w])
if __name__=='__main__':
    a,n=int(sys.argv[1]),int(sys.argv[2]); ok=cl=0
    for s in range(a,a+n):
        b=go(s)
        if isinstance(b,int): ok+=1; cl+=b
        else: print('SEED',s,b,flush=True)
    print('ok',ok,'of',n,'errors and warnings asked',cl)
