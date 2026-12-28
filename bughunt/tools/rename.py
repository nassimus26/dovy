#!/usr/bin/env python3
# rename.py FILE: asks the language server to rename each name that follows a
# mark /*@*/ in FILE, applies the edits to a copy and runs it. The copy must
# print what FILE prints. Prints the hover too.
# Settings: DOVY (the compiler that runs the programs), SERVER (the one whose
# server is asked, DOVY by default), RUNTIME (the runtime library, for dovyc).
import json,subprocess,sys,os,re,threading
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))); f=sys.argv[1]
DOVY=os.environ.get('DOVY',R+'/target/release/dovy'); exe=os.environ.get('SERVER',DOVY)
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src',DOVY_RUNTIME_DIR=os.environ.get('RUNTIME',''),DOVY_VERIFY_MIR='0')
src=open(f).read(); marks=[m.end() for m in re.finditer(r'/\*@\*/',src)]
p=subprocess.Popen([exe,'lsp'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,env=env)
threading.Timer(60,p.kill).start()
n=0
def send(m):
    b=json.dumps(m).encode(); p.stdin.write(b'Content-Length: %d\r\n\r\n'%len(b)+b); p.stdin.flush()
def recv():
    l=0
    while True:
        h=p.stdout.readline()
        if not h: raise SystemExit('closed')
        if h.strip()==b'': break
        if h.lower().startswith(b'content-length'): l=int(h.split(b':')[1])
    return json.loads(p.stdout.read(l))
def req(m,a):
    global n
    n+=1; send(dict(jsonrpc='2.0',id=n,method=m,params=a))
    while True:
        r=recv()
        if r.get('id')==n and 'method' not in r: return r.get('result',r.get('error'))
        if 'id' in r and 'method' in r: send(dict(jsonrpc='2.0',id=r['id'],result=None))
uri='file://'+os.path.abspath(f)
req('initialize',dict(processId=None,rootUri=None,capabilities={}))
send(dict(jsonrpc='2.0',method='initialized',params={}))
send(dict(jsonrpc='2.0',method='textDocument/didOpen',params=dict(textDocument=dict(uri=uri,languageId='dovy',version=1,text=src))))
def pos(o):
    b=src[:o]; return dict(line=b.count('\n'),character=len(b)-b.rfind('\n')-1)
def off(q): 
    L=src.split('\n'); return sum(len(x)+1 for x in L[:q['line']])+q['character']
for i,o in enumerate(marks):
    w=re.match(r'\w+',src[o:]).group()
    a=dict(textDocument=dict(uri=uri),position=pos(o))
    h=req('textDocument/hover',a); print(i,w,'HOVER',json.dumps((h or {}).get('contents'))[:300] if isinstance(h,dict) else h)
    nn='Zz'+w if w[0].isupper() else 'zz'+w
    r=req('textDocument/rename',dict(a,newName=nn))
    ed=[]
    if isinstance(r,dict):
        for v in (r.get('changes') or {}).values(): ed+=v
        for d in r.get('documentChanges') or []: ed+=d['edits']
    if not ed: print('   RENAME none',json.dumps(r)[:200]); continue
    t=src
    for e in sorted(ed,key=lambda e:-off(e['range']['start'])): t=t[:off(e['range']['start'])]+e['newText']+t[off(e['range']['end']):]
    g=f[:-5]+f'_r{i}.dovy'; open(g,'w').write(t)
    c=subprocess.run([DOVY,'run',g],capture_output=True,text=True)
    c0=subprocess.run([DOVY,'run',f],capture_output=True,text=True)
    ok=(c.returncode,c.stdout.replace('zz','').replace('Zz',''))==(c0.returncode,c0.stdout)
    print('   RENAME',len(ed),'ok' if ok else 'BAD '+(c.stderr or c.stdout)[:400]); os.remove(g)
p.kill(); os._exit(0)
