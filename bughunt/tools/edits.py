#!/usr/bin/env python3
# edits.py SEED COUNT [FILES]: opens a program in the language server, makes
# small edits (a number, a comparison, a line taken out or put back) and compares
# the problems it reports after each with those of `dovy check --json` on the
# same text. Without FILES, a program with private functions, inferred results,
# clauses and conditions is made for each seed.
# Settings: DOVY (the compiler), SERVER (the one whose server is asked, DOVY by
# default), RUNTIME (the runtime library, for dovyc), WORK, EDITS (per program).
import json,subprocess,sys,os,re,random,select
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOVY=os.environ.get('DOVY',R+'/target/release/dovy'); SERVER=os.environ.get('SERVER',DOVY)
W=os.environ.get('WORK','/tmp/edits'); os.makedirs(W,exist_ok=True)
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src',DOVY_RUNTIME_DIR=os.environ.get('RUNTIME',''),DOVY_VERIFY_MIR='0')
class Server:
    def __init__(s):
        s.p=subprocess.Popen([SERVER,'lsp'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,env=env); s.n=0; s.diags={}
        s.req('initialize',dict(processId=None,rootUri=None,capabilities={})); s.send(dict(jsonrpc='2.0',method='initialized',params={}))
    def send(s,m):
        b=json.dumps(m).encode(); s.p.stdin.write(b'Content-Length: %d\r\n\r\n'%len(b)+b); s.p.stdin.flush()
    def recv(s):
        l=0
        while True:
            h=s.p.stdout.readline()
            if not h: raise EOFError
            if not h.strip(): break
            if h.lower().startswith(b'content-length'): l=int(h.split(b':')[1])
        m=json.loads(s.p.stdout.read(l))
        if m.get('method')=='textDocument/publishDiagnostics': s.diags[m['params']['uri']]=(m['params'].get('version'),m['params']['diagnostics'])
        if 'id' in m and 'method' in m: s.send(dict(jsonrpc='2.0',id=m['id'],result=None))
        return m
    def req(s,m,a):
        s.n+=1; s.send(dict(jsonrpc='2.0',id=s.n,method=m,params=a))
        while True:
            r=s.recv()
            if r.get('id')==s.n and 'method' not in r: return r
def key(ds): return sorted((d['range']['start']['line']+1,d['severity']==1,d['message'].split('\n')[0]) for d in ds if d.get('severity') in (1,2))
def fresh(f):
    p=subprocess.run([DOVY,'check','--json',f],capture_output=True,text=True,env=env,timeout=100); j=json.loads(p.stdout)
    return sorted((d['start']['line'],d['severity']=='error',d['message'].split('\n')[0]) for d in j['problems'])
def program(r):
    n=lambda a=-3,b=9:r.randint(a,b); op=lambda:r.choice(['<','<=','>','>=','==','!='])
    out=[f'type Low = Int where it {op()} {n()}',f'type Full = List<Int> where it.count {r.choice([">",">="])} {n(0,2)}','fun low(v: Low): Int = v','fun full(v: Full): Int = v[0]',
         f'fun even(v: Int): Bool = v % {n(2,4)} == {n(0,1)}','type Even = Int where even(it)','fun halve(v: Even): Int = v / 2']
    names=[]
    for i in range(8):
        c=r.choice([f'if a {op()} {n()} {{\n        return {n()}\n    }}\n    return a',f'return {n()}',f'if b {op()} a {{\n        return b\n    }}\n    return a',f'var s = {n()}\n    for i in 0..<{n(1,5)} {{\n        s += {n(0,2)}\n    }}\n    return s']+([f'return {r.choice(names)}(a, {n()}) + {n(0,2)}',f'let q = {r.choice(names)}(b, a)\n    if q {op()} {n()} {{\n        print("t")\n    }}\n    return q'] if names else []))
        cl=r.choice(['','','',f' requires a {op()} {n()}',f' ensures result {op()} {n()}'])
        out.append(f'fun f{i}(a: Int, b: Int): Int{cl} {{\n    {c}\n}}'); names.append(f'f{i}')
    out.append(f'fun make(k: Int): List<Int> {{\n    var xs = [{n()}, k]\n    if k {op()} {n()} {{\n        xs.add(k)\n    }}\n    return xs\n}}')
    for i in range(6):
        b=[]
        for _ in range(r.randint(2,5)):
            f=r.choice(names); b.append(r.choice([f'let v@ = {f}(x, {n()})\n    if v@ {op()} {n()} {{\n        print("a")\n    }}',f'print(low({f}({n()}, x)))',f'print(full(make({n()})))',f'let l@ = make(x)\n    print(l@[{n(0,3)}])',f'if x {op()} {n()} {{\n        print(low(x))\n    }}',f'require(x {op()} {n()})',f'if even(x) {{\n        print(halve(x))\n    }}',f'print({n()} / {f}(x, x))']).replace('@',str(len(b))))
        out.append(f'fun u{i}(x: Int) {{\n    '+'\n    '.join(b)+'\n}')
    out.append('fun main() {\n'+''.join(f'    u{i}({n()})\n' for i in range(6))+'}')
    return '\n'.join(out)+'\n'
def edit(r,t,gone):
    k=r.random(); L=t.split('\n')
    if k<.45:
        m=r.choice(list(re.finditer(r'(?<![\w.])\d+\b',t))); return t[:m.start()]+str(r.randint(0,9))+t[m.end():]
    if k<.75:
        c=list(re.finditer(r' (<=|>=|==|!=|<|>) (?=[-\w])',t))
        if c: m=r.choice(c); return t[:m.start(1)]+r.choice(['<','<=','>','>=','==','!='])+t[m.end(1):]
    if k<.9 and gone:
        i,l=gone.pop(); L.insert(min(i,len(L)),l); return '\n'.join(L)
    c=[i for i,l in enumerate(L) if re.match(r'\s+(require\(|print\()',l)]
    if not c: return t
    i=r.choice(c); gone.append((i,L.pop(i))); return '\n'.join(L)
def one(seed,src):
    r=random.Random(seed); t=src or program(r); f=f'{W}/e{seed}.dovy'; open(f,'w').write(t); uri='file://'+f; s=Server(); v=1; gone=[]; bad=[]; hist=[t]
    s.send(dict(jsonrpc='2.0',method='textDocument/didOpen',params=dict(textDocument=dict(uri=uri,languageId='dovy',version=1,text=t))))
    for k in range(int(os.environ.get('EDITS','12'))+1):
        if k:
            t=edit(r,t,gone); v+=1; hist.append(t); s.send(dict(jsonrpc='2.0',method='textDocument/didChange',params=dict(textDocument=dict(uri=uri,version=v),contentChanges=[dict(text=t)])))
        s.req('textDocument/hover',dict(textDocument=dict(uri=uri),position=dict(line=0,character=0)))
        import time; end=time.time()+3
        open(f,'w').write(t); w=fresh(f)
        while True:
            got=key(s.diags.get(uri,(0,[]))[1])
            if got==w or time.time()>end: break
            if select.select([s.p.stdout],[],[],.3)[0]: s.recv()
        if got!=w:
            bad.append((k,[x for x in got if x not in w][:3],[x for x in w if x not in got][:3]))
            open(f'{W}/e{seed}.a.dovy','w').write(hist[-2] if k else t); open(f'{W}/e{seed}.b.dovy','w').write(t); break
    s.p.kill(); return bad
if __name__=='__main__':
    a,n=int(sys.argv[1]),int(sys.argv[2]); files=sys.argv[3:]; ok=0
    for i in range(n):
        try: b=one(a+i,open(files[i%len(files)]).read() if files else None)
        except EOFError: b='the server ended'
        if b: print('SEED',a+i,b,flush=True)
        else: ok+=1
    print('ok',ok,'of',n)
