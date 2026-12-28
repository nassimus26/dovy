#!/usr/bin/env python3
# integers.py SEED COUNT: random programs over facts on the eight types of
# integers, mixed, against the same program where each value goes through a list
# first, so that little is known of it: both must print the same, in dev and
# release builds. BAD is a false proof. Settings: DOVY, WORK.
import random,sys,os,subprocess,re
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))); W=os.environ.get('WORK','/tmp/integers'); os.makedirs(W,exist_ok=True); D=os.environ.get('DOVY',R+'/target/release/dovy')
T=['u8','i8','u16','i16','u32','i32','u64','Int']
B={'u8':(0,255),'i8':(-128,127),'u16':(0,65535),'i16':(-32768,32767),'u32':(0,2**32-1),'i32':(-2**31,2**31-1),'u64':(0,2**64-1),'Int':(-2**63,2**63-1)}
def gen(seed):
    r=random.Random(seed); out=[]; 
    for t in T: out.append(f'type C{t} = {t} where it in {max(B[t][0],r.choice([1,3,10]))}..{r.choice([40,100,120])}\nfun as{t}(v: C{t}, at: Int) {{\n    let w = "$v".to{"Int" if t!="u64" else "Int"}() ?? -1\n    if w < 1 or w > 120 {{\n        print("BAD $at $v")\n    }}\n}}')
    for i in range(12):
        ps={f'{c}':r.choice(T) for c in 'abc'}; L=[]; at=[0]; vs=dict(ps)
        def lit(t):
            lo,hi=B[t]; z=str(r.choice([x for x in (0,1,2,5,40,100,120,127,128,200,255,256,-1,-5,hi,hi-1,lo,lo+1) if lo<=x<=hi and x!=-2**63]))
            return z if t=='Int' or r.random()<.4 else f'{t}({z})'
        def e(t,d=1):
            v=[k for k,x in vs.items() if x==t]
            q=r.random()
            if d<=0 or q<.3: return r.choice(v) if v and r.random()<.8 else lit(t)
            if q<.45: s=r.choice([k for k in vs]); return f'{t}({s})' if vs[s]!=t else s
            if q<.55: return f'({e(t,d-1)} & {lit(t)})'
            if q<.62: return f'({e(t,d-1)} >> {r.randint(0,5)})'
            if q<.7: return f'({e(t,d-1)} {r.choice(["/","%"])} {r.choice(["2","3","7","10"])})'
            if q<.76: return f'{r.choice(["min","max"])}({e(t,d-1)}, {e(t,d-1)})'
            if q<.82 and v: return f'{r.choice(v)}.wrappingAdd({e(t,d-1)})'
            return f'({e(t,d-1)} {r.choice("+-*")} {e(t,d-1)})'
        def st(d):
            at[0]+=1; n=at[0]; t=r.choice(list(vs.values())); q=r.random(); op=r.choice(['<','<=','>','>=','==','!='])
            if q<.35 and d:
                k=dict(vs); b=sum([st(d-1) for _ in range(r.randint(1,2))],[]); vs.clear(); vs.update(k)
                x=sum([st(d-1) for _ in range(1)],[]) if r.random()<.4 else []; vs.clear(); vs.update(k)
                return [f'if {e(t)} {op} {e(t)} {{']+['    '+z for z in b]+(['} else {']+['    '+z for z in x] if x else [])+['}']
            if q<.5: x=e(t,2); vs[f'v{n}']=t; return [f'let v{n}: {t} = {x}']
            if q<.6: return [f'require({e(t)} {op} {e(t)})']
            if q<.68:
                return [f'if xs.count > {r.choice([0,3])} {{',f'    let p{n} = {e("Int")}',f'    if p{n} >= 0 and p{n} < xs.count {{',f'        print(xs[p{n}])','    }','}']
            if q<.74:
                return [f'if {e(t)} {op} {e(t)} {{',f'    say("t{n}", true)','} else {',f'    say("t{n}", false)','}']
            return [f'as{t}({e(t)}, {n})']
        for _ in range(r.randint(3,6)): L+=st(2)
        out.append(f'fun f{i}({", ".join(f"{k}: {v}" for k,v in ps.items())}, xs: List<Int>) {{\n    '+'\n    '.join(L)+'\n}'); out[-1]=(out[-1],ps)
    return out
def same(o): return o
def build(fs,seed,plain):
    # plain: the same program where every value goes through text, so nothing is known
    src='fun say(s: String, b: Bool) {\n    print("$s $b")\n}\nfun run(f: () -> Unit) {\n    let e = catchFailure(f).err()\n    print(if e == null then "ok" else "stopped")\n}\n'
    main=''
    r=random.Random(seed+7)
    for x in fs:
        if isinstance(x,str): src+=x+'\n'; continue
        s,ps=x; src+=s+'\n'; n=re.match(r'fun (\w+)',s)[1]
        for _ in range(14):
            a=[]
            for t in ps.values():
                lo,hi=B[t]; v=r.choice([0,1,2,5,40,100,120,hi,hi-1,lo,lo+1,r.randint(lo,hi),r.randint(0,130)]); v=min(max(v,lo),hi); v=v+1 if v==-2**63 else v; a.append(str(v))
            main+=f'    run {{ {n}({", ".join(a)}, [1, 2, 3]) }}\n'
    if plain:
        for t in T: src=re.sub(r'(?m)^(fun f\d+\(.*)$',r'\1',src)
    return src+'fun main() {\n'+main+'}\n'
def sh(c,t=120):
    try: p=subprocess.run(c,capture_output=True,text=True,timeout=t,errors='replace',env=dict(os.environ,DOVY_VERIFY_MIR='0')); return p.returncode,p.stdout,p.stderr
    except subprocess.TimeoutExpired: return 'timeout','',''
def go(seed):
    fs=gen(seed); f=f'{W}/u{seed}.dovy'
    for _ in range(80):
        open(f,'w').write(build(fs,seed,False)); c,x,e=sh([D,'build',f,'-o',f[:-5]])
        if c==0: break
        L=open(f).read().split('\n'); m=re.search(r'error: ([^\n]*)\n\s*--> [^\n]*:(\d+):',e)
        if not m: return ('?',e[:400])
        n=int(m[2])-1
        while n>=0 and not L[n].startswith('fun f'): n-=1
        if n<0: return ('BUILD',e[:500])
        k=re.match(r'fun (f\d+)',L[n])[1]
        if 'never' not in m[1] and 'does not fit' not in m[1] and 'overflow' not in m[1] and 'out of' not in m[1] and 'range' not in m[1] and not go.q.get(m[1][:40]): go.q[m[1][:40]]=1; print('NOTE',seed,m[1][:200],L[int(m[2])-1].strip())
        fs=[x for x in fs if isinstance(x,str) or not x[0].startswith(f'fun {k}(')]
    a=sh([f[:-5]]); bad=[l for l in a[1].split('\n') if l.startswith('BAD')]
    if a[0]!=0 or bad: return ('BAD',a[0],bad[:4],a[2][-200:])
    # the reference: the parameters and lets are laundered
    s=build(fs,seed,False); s=re.sub(r'(?m)^    (\s*)let (v\d+): (\w+) = (.*)$',lambda m:f'    {m[1]}let {m[2]}: {m[3]} = l{m[3]}({m[4]})',s)
    s=re.sub(r'(?m)^(fun f\d+)\((.*), xs: List<Int>\) \{$',lambda m:m[1]+'('+re.sub(r'\b([abc]): (\w+)',r'\1q: \2',m[2])+', xs: List<Int>) {\n'+'\n'.join(f'    let {p}: {t} = l{t}({p}q)' for p,t in re.findall(r'\b([abc]): (\w+)',m[2])),s)
    for t in T: s+=f'@Inline(never)\nfun l{t}(x: {t}): {t} {{\n    let s = "$x"\n    return s.to{ {"Int":"Int"}.get(t,"") or "Int"}().must() ?? x\n}}\n' if 0 else f'lazy let k{t}: List<{t}> = [0]\nfun l{t}(x: {t}): {t} {{\n    var ys = [k{t}[0]]\n    ys[0] = x\n    for i in 0..<ys.count {{\n        if ys[i] != x {{\n            return 0\n        }}\n    }}\n    return ys[ys.count - 1]\n}}\n'
    g=f[:-5]+'r.dovy'; open(g,'w').write(s); c,x,e=sh([D,'build',g,'-o',g[:-5]])
    if c!=0: return ('REF',e[:300])
    b=sh([g[:-5]]); rr=[]
    if a[1]!=b[1]: rr.append(('DIFFREF',[(p,q) for p,q in zip(a[1].split('\n'),b[1].split('\n')) if p!=q][:3]))
    c,x,e=sh([D,'build','--release',f,'-o',f[:-5]]); d=sh([f[:-5]])
    if d[1]!=a[1]: rr.append('DIFFREL')
    if rr: return rr
    for z in (f,g,f[:-5],g[:-5]): os.remove(z)
    return len([x for x in fs if not isinstance(x,str)])
go.q={}
a,n=int(sys.argv[1]),int(sys.argv[2]); ok=k=0
for s in range(a,a+n):
    x=go(s)
    if isinstance(x,int): ok+=1; k+=x
    else: print('SEED',s,x,flush=True)
print('ok',ok,'of',n,'functions',k)
