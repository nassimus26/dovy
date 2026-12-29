#!/usr/bin/env python3
# consumes.py SEED COUNT: random functions that hold a `@MustConsume` object through
# branches, loops, jumps, `match`, `?`, failures, other names and lambdas. Each is an
# error, or not, as the paths of 10.14 say, which are followed here. Settings: DOVY,
# DOVYC, WORK.
import random,sys,subprocess,os,re
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOVY=os.environ.get('DOVY',R+'/target/release/dovy'); DOVYC=os.environ.get('DOVYC'); W=os.environ.get('WORK','/tmp/consumes'); os.makedirs(W,exist_ok=True)
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src')
HEAD='''@MustConsume
class Tx(pub let name: String) {
    pub var n: Int = 0
    pub fun put(x: Int) {
        n += x
    }
    @Consumes
    pub fun commit() {
        n = 0
    }
    @Consumes
    pub fun roll(k: Int): Int = k
}
class Shelf(pub var tx: Tx?)
pub fun begin(): Tx = Tx("t")
pub fun take(t: Tx) {
    t.commit()
}
pub fun c(k: Int): Bool = k % 3 == 1
pub fun may(k: Int): Result<Int> = if k > 2 { Err(Bad(k)) } else { Ok(k) }
pub value Bad(n: Int) : Error {
    pub get message: String = "bad"
}
'''
class G:
    def __init__(s,r): s.r=r; s.n=0
    def block(s,vs,d,loop,own=True):
        # A list of statements, as trees. vs: names in reach, with whether each is a `var`.
        r=s.r; vs=dict(vs); o=[]
        for i in range(r.randint(1,4)):
            t=s.st(vs,d,loop); o.append(t)
            if t[0] in('let','name'): vs[t[1]]=t[2]
            if t[0] in('ret','brk','cont','fail'): break
        # Most of the objects are consumed in the end.
        end=[f'{t[1]}' for t in o if t[0] in('let','name') and r.random()<.8]; j=len(o)-(o[-1][0] in('ret','brk','cont','fail'))
        o[j:j]=[('eat',v,f'{v}.commit()') for v in end]
        return o
    def st(s,vs,d,loop):
        r=s.r; s.n+=1; x=f't{s.n}'; k=r.random(); v=r.choice(list(vs)) if vs else None; q=r.randint(0,9)
        if not vs or k<.12: return ('let',x,r.random()<.4)
        if k<.2: return ('call',f'{v}.put({q})')
        if k<.42: return ('eat',v,r.choice([f'{v}.commit()',f'_ = {v}.roll({q})',f'take({v})',f'shelf.tx = {v}',f'keep.add({v})',f'let l{s.n} = {{ -> {v}.commit() }}',f'let l{s.n} = [{v}]',f'let l{s.n} = {v}.roll({q})']))
        if k<.46: return ('name',x,r.random()<.3,v)
        if k<.5 and any(vs.values()): return ('set',r.choice([a for a in vs if vs[a]]))
        if k<.53: return ('ques',q)
        if k<.56: return ('ret',v) if r.random()<.3 else ('ret',None)
        if k<.575: return ('fail',)
        if k<.63 and loop: return (r.choice(['brk','cont']),q)
        if d==0: return ('eat',v,f'{v}.commit()')
        if k<.8: return ('if',q,s.block(vs,d-1,loop),s.block(vs,d-1,loop) if r.random()<.6 else None)
        if k<.86: return ('match',q,[s.block(vs,d-1,loop) for _ in range(r.randint(2,3))])
        if k<.9: return ('for',s.block(vs,d-1,True))
        if k<.95: return ('while',q,s.block(vs,d-1,True))
        return ('true',s.block(vs,d-1,True)+[('brk',q)] if r.random()<.6 else s.block(vs,d-1,True))
def text(b,p,o):
    for t in b:
        k=t[0]
        if k=='let': o.append(p+('var ' if t[2] else 'let ')+f'{t[1]} = begin()')
        elif k=='call': o.append(p+t[1])
        elif k=='eat': o.append(p+t[2])
        elif k=='name': o.append(p+('var ' if t[2] else 'let ')+f'{t[1]} = {t[3]}')
        elif k=='set': o.append(p+f'{t[1]} = begin()')
        elif k=='ques': o.append(p+f'_ = may(k + {t[1]})?')
        elif k=='ret': o.append(p+('return Ok(null)' if not t[1] else f'return Ok({t[1]})'))
        elif k=='fail': o.append(p+'fail("no")')
        elif k in('brk','cont'): o.append(p+('break' if k=='brk' else 'continue'))
        elif k=='if':
            o.append(p+f'if c(k + {t[1]}) {{'); text(t[2],p+'    ',o)
            if t[3] is not None: o.append(p+'} else {'); text(t[3],p+'    ',o)
            o.append(p+'}')
        elif k=='match':
            o.append(p+f'match k + {t[1]} {{')
            for i,b2 in enumerate(t[2]): o.append(p+('    else -> {' if i==len(t[2])-1 else f'    {i} -> {{')); text(b2,p+'        ',o); o.append(p+'    }')
            o.append(p+'}')
        else:
            o.append(p+{'for':'for i in 0..<k {','while':f'while c(k + {t[1] if k=="while" else 0}) {{','true':'while true {'}[k]); text(t[-1],p+'    ',o); o.append(p+'}')
# The state: the names that may still hold an object to consume, or None where no
# path comes. `loop` gathers the states at the jumps.
class Bad(Exception): pass
# Known: must_consume_missed.dovy; an error that only the second turn of a loop shows.
class Later(Bad): pass
def join(a,b): return b if a is None else a if b is None else a|b
def run(b,st,loop,outer):
    mine=set()
    for t in b:
        if st is None: break
        k=t[0]
        if k=='let': mine.add(t[1]); st=st|{t[1]}
        elif k=='eat': st=st-{t[1]}
        elif k=='name': mine.add(t[1]); st=(st-{t[3]})|{t[1]}
        elif k=='set':
            if t[1] in st: raise Bad()
            st=st|{t[1]}
        elif k=='ret':
            if st-{t[1]}: raise Bad()
            st=None
        elif k=='fail': st=None
        elif k in('brk','cont'):
            inside=(outer|mine)-loop['out']
            if st&inside: raise Bad()
            loop[k].append(st); st=None
        elif k=='if': a=run(t[2],st,loop,outer|mine); st=join(a,run(t[3],st,loop,outer|mine) if t[3] is not None else st)
        elif k=='match':
            z=None
            for b2 in t[2]: z=join(z,run(b2,st,loop,outer|mine))
            st=z
        elif k in('for','while','true'):
            s=st
            while True:
                l={'brk':[],'cont':[],'out':outer|mine}
                try: e=run(t[-1],s,l,outer|mine)
                except Bad:
                    if s!=st: raise Later()
                    raise
                for x in l['cont']: e=join(e,x)
                n=join(s,e)
                if n==s: break
                s=n
            z=None if k=='true' else s
            for x in l['brk']: z=join(z,x)
            st=z
    if st is not None and st&mine: raise Bad()
    return None if st is None else st-mine
def sh(c,t=100):
    try: p=subprocess.run(c,capture_output=True,text=True,env=env,timeout=t,errors='replace'); return p.returncode,p.stdout,p.stderr
    except subprocess.TimeoutExpired: return 'timeout','',''
def go(seed):
    r=random.Random(seed); o=HEAD.rstrip('\n').split('\n'); want={}; at=[]
    for i in range(20):
        b=G(r).block({},3,False); a=len(o)+1
        o.append(f'pub fun go{i}(k: Int, shelf: Shelf): Result<Tx?> {{'); o.append('    var keep: List<Tx> = []'); text(b,'    ',o)
        try: end=run(b,frozenset(),None,frozenset()); want[i]=False
        except Later: want[i]=None; end=0
        except Bad: want[i]=True; end=0
        if b[-1][0] not in('ret','fail'): o.append('    return Ok(null)')
        o.append('}'); at.append((a,len(o)))
    o.append('fun main() {\n    print(1)\n}'); f=f'{W}/m{seed}.dovy'; open(f,'w').write('\n'.join(o)+'\n'); bad=[]; outs=[]
    for exe in [DOVY]+([DOVYC] if DOVYC else []):
        c,x,e=sh([exe,'check',f]); got=set(); L=[]
        for m in re.finditer(r'^error: ([^\n]*)\n *--> [^\n]*?:(\d+):',e,re.M):
            if 'MustConsume' not in m[1]: bad.append(('OTHER',m[1][:150],o[int(m[2])-1].strip())); continue
            i=next(i for i,(a,b) in enumerate(at) if a<=int(m[2])<=b); got.add(i); L.append((m[1],m[2]))
        outs.append(sorted(L))
        for i in want:
            if want[i] is not None and want[i]!=(i in got) and not any(b[0]=='OTHER' for b in bad): bad.append((os.path.basename(exe),f'go{i}','line',at[i][0],'MISSING' if want[i] else 'WRONG ERROR'))
    if len(outs)>1 and outs[0]!=outs[1]: bad.append(('LISTS DIFFER',[x for x in outs[0] if x not in outs[1]][:2],[x for x in outs[1] if x not in outs[0]][:2]))
    if not bad: os.remove(f)
    return bad,sum(x is True for x in want.values())
if __name__=='__main__':
    a,n=int(sys.argv[1]),int(sys.argv[2]); ok=k=0
    for s in range(a,a+n):
        b,e=go(s); k+=e
        if b: print('SEED',s,b[:5],flush=True)
        else: ok+=1
    print('ok',ok,'of',n,'functions refused',k,'of',n*20)
