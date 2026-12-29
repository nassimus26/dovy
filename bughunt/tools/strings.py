#!/usr/bin/env python3
# strings.py SEED COUNT: random functions on strings whose `byteCount` is tested,
# then changed (joined, cut, trimmed, in capitals, replaced, repeated, built), with
# letters that take 1 to 4 bytes and that change size in capitals. Each test and each
# type with a condition is compared with the count seen by a function that the
# compiler knows nothing of. Settings: DOVY, DOVYC, RUNTIME, WORK.
import random,sys,subprocess,os,re
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOVY=os.environ.get('DOVY',R+'/target/release/dovy'); DOVYC=os.environ.get('DOVYC'); W=os.environ.get('WORK','/tmp/strings'); os.makedirs(W,exist_ok=True)
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src',DOVY_RUNTIME_DIR=os.environ.get('RUNTIME',''),DOVY_VERIFY_MIR='0')
IN=['','a','ab','  ','  a ','abc abc','é','ß','ŉ','İ','ﬁ','😀','ⱥ','aéß😀','\\n','xxxxxxxxxx','ǰ','ΐ','a,b,c',' é ']
class G:
    def __init__(s,r): s.r=r; s.n=0; s.types={}
    def ty(s,lo,hi):
        k=f'S{lo}_{hi}'; s.types[k]=f'type {k} = String where it.byteCount in {lo}..{hi}'; return k
    def ex(s,vs):
        r=s.r; v=lambda: r.choice(vs); l=lambda: '"'+r.choice(['','x','é','😀','ab',' ','ß'])+'"'
        return r.choice([v,lambda:f'{v()} + {v()}',lambda:f'{v()} + {l()}',lambda:f'{l()} + {v()}',lambda:f'"{r.choice(["","-","é"])}${{{v()}}}{r.choice(["","!","ß"])}"',lambda:f'"${{{v()}}}${{{v()}}}"',lambda:f'{v()}.trim()',lambda:f'{v()}.trimStart()',lambda:f'{v()}.trimEnd()',lambda:f'{v()}.upper()',lambda:f'{v()}.lower()',lambda:f'{v()}.replace({l()}, {l()})',lambda:f'{v()}.repeat({r.randint(0,3)})',lambda:f'{v()}.repeat(n)',
            lambda:f'if n > {r.randint(0,3)} {{ {v()} }} else {{ {l()} }}',lambda:l(),lambda:f'"$n"',lambda:f'[{v()}, {v()}].join({l()})',lambda:f'({v()}.split({l()}).last ?? {l()})',lambda:f'{v()}.reversed()',lambda:f'{v()}.padStart({r.randint(0,4)})',lambda:f'{v()}.padEnd({r.randint(0,4)})',lambda:f'{v()}.take({r.randint(0,3)})',lambda:f'{v()}.drop({r.randint(0,3)})',lambda:f'({v()}.lines().first ?? {l()})',lambda:f'{v()}.chars().toList().map {{ "$it" }}.join("")',lambda:f'{v()}.normalized()'])()
    def test(s,vs):
        r=s.r; v=r.choice(vs)
        return r.choice([f'{v}.byteCount {r.choice(["<","<=",">",">=","==","!="])} {r.randint(0,6)}',f'{v}.isEmpty',f'not {v}.isEmpty',f'{v} == ""',f'{v} != ""',f'{v}.byteCount < {r.choice(vs)}.byteCount',f'{v}.byteCount == {r.choice(vs)}.byteCount + {r.randint(0,2)}',f'{v} == {r.choice(vs)}',f'{v}.startsWith("x")',f'{v}.contains("é")'])
    def st(s,vs,ms,d,p):
        r=s.r; s.n+=1; n=s.n; k=r.random()
        if k<.3: x=f't{n}'; o=[p+f'let {x} = {s.ex(vs)}']; vs.append(x); return o
        if k<.45: x=f'm{n}'; o=[p+f'var {x}: String = {s.ex(vs)}']; vs.append(x); ms.append(x); return o
        if k<.6 and ms: x=r.choice(ms); return [p+(f'{x} = {s.ex(vs)}' if r.random()<.6 else f'{x} += {s.ex(vs)}')]
        if k<.72:
            lo=r.randint(0,3); t=s.ty(lo,lo+r.randint(0,8)); lo,hi=t[1:].split('_'); x=f'c{n}'; v=r.choice(vs)
            return [p+f'_ = catchFailure<Unit> {{',p+f'    let {x}: {t} = {v}',p+f'    look({x}, {lo}, {hi}, {n})',p+'}']
        if d==0: return [p+f'say("{n}", {s.test(vs)})']
        if k<.8:
            x=f'i{n}'; return [p+f'for {x} in 0..<{r.randint(1,3)} {{']+s.block(vs,ms,d-1,p+'    ')+[p+'}']
        if k<.85: return [p+f'require({s.test(vs)})']
        a,b=r.choice(vs),0; t=s.test(vs)
        o=[p+f'if {t} {{',p+f'    say("{n}", true)']+s.block(vs,ms,d-1,p+'    ')
        if r.random()<.6: o+=[p+'} else {',p+f'    say("{n}", false)']+s.block(vs,ms,d-1,p+'    ')
        return o+[p+'}']
    def block(s,vs,ms,d,p):
        vs,ms=vs[:],ms[:]; o=[]
        for _ in range(s.r.randint(1,4)): o+=s.st(vs,ms,d,p)
        # What is seen of each string, by a function that knows nothing of it.
        return o+[p+f'show({vs[-1]})']
def gen(seed):
    r=random.Random(seed); g=G(r); f=''
    for i in range(6): f+=f'pub fun f{i}(a: String, b: String, n: Int) {{\n'+'\n'.join(g.block(['a','b'],[],3,'    '))+'\n}\n'
    return '\n'.join(g.types.values())+'''
pub fun look(s: String, lo: Int, hi: Int, at: Int) {
    let n = s.bytes().count
    if n < lo or n > hi {
        print("BAD $n at $at")
    }
}
pub fun say(at: String, b: Bool) {
    print("$at $b")
}
pub fun show(s: String) {
    print("[$s] ${s.bytes().count}")
}
'''+f+'fun main() {\n    let all = ['+', '.join(f'"{x}"' for x in IN)+']\n    for (i, a) in all.indexed() {\n        for k in 0..<4 {\n            let b = all[(i * 7 + k * 3) % all.count]\n'+''.join(f'            _ = catchFailure<Unit> {{ f{i}(a, b, k) }}\n' for i in range(6))+'        }\n    }\n    print("end")\n}\n'
# The same program, where each string goes through a function that hides it.
def hidden(t):
    i=t.index('pub fun f0'); j=t.index('fun main()'); b=t[i:j]
    b=re.sub(r'(let [tc]\d+(?:: \w+)? = )(.+)',r'\1hide(\2)',b); b=re.sub(r'(var m\d+: String = )(.+)',r'\1hide(\2)',b); b=re.sub(r'^( +m\d+ = )(.+)$',r'\1hide(\2)',b,flags=re.M)
    b=re.sub(r'\b([abmtc]\d*)\.byteCount',r'hide(\1).byteCount',b); b=re.sub(r'\b([abmtc]\d*)\.isEmpty',r'hide(\1).isEmpty',b); b=re.sub(r'\b([abm t]\d*) (==|!=) ',lambda m: f'hide({m[1]}) {m[2]} ' if m[1].strip() else m[0],b)
    return t[:i]+'pub fun hide(s: String): String = s\n'+b+t[j:]
def sh(c,t=100):
    try: p=subprocess.run(c,capture_output=True,text=True,env=env,timeout=t,errors='replace'); return p.returncode,p.stdout,p.stderr
    except subprocess.TimeoutExpired: return 'timeout','',''
def clean(exe,t,f,g):
    # Takes out what is refused; the lines of `g`, its twin, go too.
    L=t.split('\n'); T=g.split('\n'); k=0; notes=set()
    for _ in range(40):
        open(f,'w').write('\n'.join(L)); c,x,e=sh([exe,'check',f])
        if c==0: return L,T,k,notes
        hit=sorted({int(m[2]) for m in re.finditer(r'^error: ([^\n]*)\n *--> [^\n]*?:(\d+):',e,re.M)})
        for m in re.finditer(r'^error: ([^\n]*)\n',e,re.M): notes.add(re.sub(r'`[^`]*`','`..`',m[1])[:80])
        if not hit: return None,e[:600],k,notes
        for h in hit[:1] if len(hit)>30 else hit:
            s=L[h-1]
            if re.match(r' *let c\d+: ',s):
                w=re.match(' *',s)[0]; L[h-1]=T[h]=w+'say("x", true)'; L[h]=T[h+1]=w+'say("y", true)'; k+=1; continue
            if s.strip().startswith('if '): new=re.sub(r'if .* \{$','if n > 1 {',s)
            elif re.match(r' *(let|var) ',s) and '= ' in s: new=s[:s.index('= ')]+'= "q"'
            elif 'say(' in s or 'require(' in s or re.match(r' *m\d+ (\+=|=)',s): new=re.match(' *',s)[0]+'say("x", true)'
            else: return None,s+e[:600],k,notes
            if new==s: new=re.match(' *',s)[0]+'say("x", true)'
            L[h-1]=new; T[h]=new; k+=1
    return None,'TOO MANY',k,notes
def go(seed):
    t=gen(seed); g=hidden(t); f=f'{W}/s{seed}.dovy'; L,T,k,notes=clean(DOVY,t,f,g)
    if L is None: return ('ERR',T),notes
    h=f[:-5]+'r.dovy'; open(h,'w').write('\n'.join(T)); outs=[]; bad=[]
    c,x,e=sh([DOVY,'build',h,'-o',h[:-5]])
    if c!=0: return ('REF',e[:500]),notes
    ref=sh([h[:-5]],30)
    for exe in [DOVY]+([DOVYC] if DOVYC else []):
        for rel in ([],['--release']):
            c,x,e=sh([exe,'build',f,'-o',f[:-5]]+rel)
            if c!=0: bad.append(('BUILD',os.path.basename(exe),e[:500])); continue
            a=sh([f[:-5]],30)
            if 'BAD' in a[1] or a[1]!=ref[1]: bad.append(('DIFF',os.path.basename(exe),rel,[(i,p,q) for i,(p,q) in enumerate(zip(a[1].split('\n'),ref[1].split('\n'))) if p!=q or 'BAD' in p][:3],a[0]))
    if not bad:
        for z in (f,h,f[:-5],h[:-5]): os.path.exists(z) and os.remove(z)
    return bad,notes
if __name__=='__main__':
    a,n=int(sys.argv[1]),int(sys.argv[2]); ok=0; N=set()
    for s in range(a,a+n):
        b,z=go(s); N|=z
        if b: print('SEED',s,b,flush=True)
        else: ok+=1
    print('ok',ok,'of',n)
    if os.environ.get('NOTES'): print('\n'.join(sorted(N)))
