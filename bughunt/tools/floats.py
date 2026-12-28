#!/usr/bin/env python3
# floats.py SEED COUNT: random functions over `f64`, `f32` and conditions on them,
# with NaN, the infinities, -0.0 and numbers that round. Each value of a type with
# a condition, each `requires` and each test is asked again by a function that the
# compiler knows nothing of. BAD is a condition taken as met that is not, or a test
# taken out that had the other answer. Settings: DOVY, DOVYC (the listings are
# compared where it is set), RUNTIME, WORK.
import random,sys,subprocess,os,re
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOVY=os.environ.get('DOVY',R+'/target/release/dovy'); DOVYC=os.environ.get('DOVYC'); W=os.environ.get('WORK','/tmp/floats'); os.makedirs(W,exist_ok=True)
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src',DOVY_RUNTIME_DIR=os.environ.get('RUNTIME',''),DOVY_VERIFY_MIR='0')
CONDS=[('Part','it >= 0.0 and it <= 1.0'),('Pos','it > 0.0'),('Low','it < 0.5'),('Big','it >= 1e10'),('Neg','it <= -0.5'),('Real','it >= -1e300 and it <= 1e300')]
def head():
    o='lazy let hold: List<f64> = [0.0]\nfun far(x: f64): f64 {\n    var ys = [hold[0]]\n    ys[0] = x\n    return ys[ys.count - 1]\n}\nfun near(x: f32): f32 {\n    var ys = [f32(0.0)]\n    ys[0] = x\n    return ys[ys.count - 1]\n}\nfun ask(n: Int): Bool = "$n".byteCount > 1\nfun same(what: Bool, x: Bool, at: Int) {\n    if what != x {\n        print("BAD test $at")\n    }\n}\n'
    for n,c in CONDS:
        for t,s,fn in (('f64','','far'),('f32','F','near')):
            if t=='f32' and n=='Real': c='it >= -1e30 and it <= 1e30'
            o+=f'type {n}{s} = {t} where {c}\nfun use{n}{s}(v: {n}{s}, at: Int) {{\n    let w = {fn}(v)\n    if not ({re.sub(chr(92)+"bit"+chr(92)+"b","w",c)}) {{\n        print("BAD $at $v")\n    }}\n}}\n'
    o+='fun half(x: f64): f64 requires x >= 0.0 and x <= 100.0 ensures result >= 0.0 and result <= 50.0 = x / 2.0\nfun pos(x: f64): f64 ensures result > 0.0 = if x > 0.0 then x else 1.0\n'
    return o
LIT=['0.0','-0.0','0.5','1.0','0.1','0.3','-1.0','2.0','1e10','1e300','100.0','0.30000000000000004','16777217.0','1e-320']
def gen(seed):
    out=[head()]
    for i in range(12):
        r=random.Random(f'{seed}-{i}'); T={'f64':['x','y'],'f32':['u']}; k=[0]
        def lit(t): v=r.choice(LIT if t=='f64' else [l for l in LIT if l not in('1e300','1e-320')]); return v if t=='f64' else f'f32({v})'
        def e(t,d=1):
            v=r.choice(T[t]); q=r.random()
            if d<=0 or q<.4: return v if r.random()<.85 else lit(t)
            if q<.6: return f'({e(t,d-1)} {r.choice("+-*/")} {e(t,d-1)})'
            if q<.68: return f'(-{v})'
            if q<.76: return f'{r.choice(["min","max"])}({e(t,d-1)}, {e(t,d-1)})'
            if q<.8: return f'clamp({v}, {lit(t)}, {lit(t)})' if 0 else f'{v}.abs()'
            if q<.88: return f'f64({r.choice(T["f32"])})' if t=='f64' else f'f32({r.choice(T["f64"])})'
            if q<.92: return f'{t}(n)'
            return r.choice([f'pos({v})',f'half({v})',f'{v}.sqrt()']) if t=='f64' else v
        def cmp(t,at):
            a,b,op=e(t,1),r.choice([lit(t),lit(t),r.choice(T[t])]),r.choice(['<','<=','>','>=','==','!=']); return f'{a} {op} {b}',(a,op,b,t)
        def st(d):
            k[0]+=1; at=i*1000+k[0]; q=r.random(); t=r.choice(['f64','f64','f32'])
            if q<.4: n=r.choice(CONDS)[0]; return [f'use{n}{"F" if t=="f32" else ""}({e(t)}, {at})']
            if q<.55:
                c,(a,op,b,_)=cmp(t,at); f='far' if t=='f64' else 'near'; j=f'b{k[0]}'
                return [f'var {j} = false',f'if {c} {{',f'    {j} = true','}',f'same({j}, {f}({a}) {op} {f}({b}), {at})']
            if q<.75 and d:
                s={x:list(y) for x,y in T.items()}; c=cmp(t,at)[0]; h=r.choice([f'if {c} {{',f'if {c} and {cmp(t,at)[0]} {{',f'if {c} or {cmp(t,at)[0]} {{',f'if not ({c}) {{','for w%d in 0..<2 {'%k[0]])
                b=sum([st(d-1) for _ in range(r.randint(1,3))],[]); T.update({x:list(y) for x,y in s.items()}); el=[]
                if h.startswith('if') and r.random()<.2: b.append('return')
                if h.startswith('if') and r.random()<.5: el=['} else {']+['    '+x for x in st(d-1)]; T.update({x:list(y) for x,y in s.items()})
                return [h]+['    '+x for x in b]+el+['}']
            if q<.85: j=f'z{k[0]}'; x=e(t,2); T[t].append(j); return [f'let {j} = {x}']
            if q<.93: v='u' if t=='f32' else r.choice('xy'); return [r.choice([f'{v} = {e(t)}',f'{v} += {lit(t)}',f'{v} *= {lit(t)}'])]
            return [f'require({cmp(t,at)[0]})']
        body=sum([st(2) for _ in range(r.randint(4,8))],[])
        out.append(f'fun t{i}(x0: f64, y0: f64, u0: f32, n: Int) {{\n    var x = x0\n    var y = y0\n    var u = u0\n'+'\n'.join('    '+l for l in body)+'\n}')
    out.append('fun main() {\n    let nan = far(0.0) / far(0.0)\n    let inf = far(1.0) / far(0.0)\n    let all = [0.0, -0.0, 0.5, 1.0, -1.0, 0.1, 0.30000000000000004, 1e10, 16777217.0, 1e300, nan, inf, -inf, 1e-320, 100.0]\n    for x in all {\n        for y in all {\n            for u in [f32(0.0), f32(0.1), f32(1e10), f32(nan), f32(-1.0), f32(16777216.0)] {\n                for n in [0, 1, 9007199254740993, -5] {\n'+''.join(f'                    _ = catchFailure<Unit> {{ t{i}(x, y, u, n) }}\n' for i in range(12))+'                }\n            }\n        }\n    }\n}\n')
    return '\n'.join(out).split('\n')
def sh(c,t=100):
    try: p=subprocess.run(c,capture_output=True,text=True,env=env,timeout=t,errors='replace'); return p.returncode,p.stdout,p.stderr
    except subprocess.TimeoutExpired: return 'timeout','',''
def go(seed):
    L=gen(seed); f=f'{W}/f{seed}.dovy'; o=f[:-5]
    for _ in range(80):
        open(f,'w').write('\n'.join(L)); c,x,e=sh([DOVY,'build',f,'-o',o])
        if c==0: break
        hit=[(int(m[2]),m[1]) for m in re.finditer(r'error: ([^\n]*)\n\s*--> [^\n]*:(\d+):\d+',e)]; ok=False
        for l,m in hit:
            z=L[l-1]; ind=z[:len(z)-len(z.lstrip())]
            if 'never' not in m: return ('BUILD',m,z.strip())
            if re.match(r'\s*(use\w+\(|[xyu] |require)',z): L[l-1]=ind+'print("")' if 0 else ind+'_ = n'; ok=True
            elif re.match(r'\s*let',z): L[l-1]=re.sub(r'= .*','= x' if 'f32(' not in z else '= u',z); ok=True
            else: L[l-1]=re.sub(r'(half)\(','pos(',z); ok=True
        if not ok: return ('BUILD',e[:600])
    else: return ('LOOP',e[:400])
    bad=[]
    if DOVYC:
        a,b=sh([DOVY,'check',f,'--facts']),sh([DOVYC,'check',f,'--facts'])
        if a!=b: bad.append(('DIFFERS',[z for z in zip((a[1]+a[2]).split('\n'),(b[1]+b[2]).split('\n')) if z[0]!=z[1]][:2]))
    pr=sh([DOVY,'check',f,'--facts'])[1].count('  proved ')
    for rel in ([],['--release']):
        if rel: sh([DOVY,'build',f,'-o',o]+rel)
        c,x,e=sh([o],60); w=sorted(set(l for l in x.split('\n') if l.startswith('BAD')))
        if c!=0 or w: bad.append((rel,c,w[:4],e[-200:]))
    if bad: return bad
    for z in (f,o): os.remove(z)
    return pr
if __name__=='__main__':
    a,n=int(sys.argv[1]),int(sys.argv[2]); ok=u=0
    for s in range(a,a+n):
        b=go(s)
        if isinstance(b,int): ok+=1; u+=b
        else: print('SEED',s,b,flush=True)
    print('ok',ok,'of',n,'proved',u)
