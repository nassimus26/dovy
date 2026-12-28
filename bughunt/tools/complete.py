#!/usr/bin/env python3
# complete.py FILE: asks the language server what may be written at each mark
# (the marks /*@*/ are taken out of FILE first). Prints how many names it
# gives, the first ones, and which of WORDS are among them.
# Settings: DOVY (the compiler that runs the programs), SERVER (the one whose
# server is asked, DOVY by default), RUNTIME (the runtime library, for dovyc).
import json,subprocess,sys,os,re,threading
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))); f=sys.argv[1]
DOVY=os.environ.get('DOVY',R+'/target/release/dovy'); exe=os.environ.get('SERVER',DOVY)
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src',DOVY_RUNTIME_DIR=os.environ.get('RUNTIME',''),DOVY_VERIFY_MIR='0')
raw=open(f).read(); parts=raw.split('/*@*/'); src=''.join(parts); marks=[sum(len(x) for x in parts[:k+1]) for k in range(len(parts)-1)]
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
    a=dict(textDocument=dict(uri=uri),position=pos(o))
    r=req('textDocument/completion',a); it=r.get('items',[]) if isinstance(r,dict) else r or []
    l=[x['label'] for x in it]; print(i,src[src.rfind(chr(10),0,o)+1:o].strip(),'|',len(l),l[:8],[w for w in os.environ.get('WORDS','').split() if w in l])
p.kill(); os._exit(0)
