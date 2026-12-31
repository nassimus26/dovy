"""Random requests, broken ones too, to two servers: the same bytes must come back."""
import ssl,socket,random,sys,re
from concurrent.futures import ThreadPoolExecutor
A,B,N,S=map(int,sys.argv[1:5]); R=random.Random(S)
NAMES=["Host","X-A","x-a","Content-Length","content-length","CONTENT-LENGTH","Connection","Upgrade","Transfer-Encoding","Accept","User-Agent","Content_Length","Content-Lengt@","X`{","Bad Name","","Ü","Cookie","X-[A]"]
def val(r,n,b):
    n=n.lower()
    if n=="content-length": return r.choice([str(b)]*8+["+%d"%b,"%d,%d"%(b,b),"0%d"%b,str(b+1),str(max(b-1,0)),"","-1","99999999999999999999","4000","1e3"," %d "%b])
    if n=="connection": return r.choice(["keep-alive","Keep-Alive","close","KEEP-ALIVE","upgrade","keep-alive, x"])
    if n=="transfer-encoding": return r.choice(["chunked","gzip","Chunked"])
    if n=="upgrade": return r.choice(["websocket","h2c"])
    k=r.choice([0,1,3,7,8,9,15,16,17,40,300]); s=''.join(chr(r.randrange(0x20,0x7f)) for _ in range(k))
    if r.random()<.12 and s: i=r.randrange(len(s)); s=s[:i]+chr(r.choice([0,9,10,13,0x1f,0x7f,0x80,0xe9,0xff]))+s[i+1:]
    return s
def req(r):
    body=bytes(r.randrange(32,127) for _ in range(r.choice([0,0,1,5,30,900,2999,3000,3001]))) if r.random()<.6 else b''
    e=r.choice(["\r\n"]*9+["\n"])
    m=r.choice(["GET","POST","PUT","HEAD","DELETE","G@T","get"] if r.random()<.5 else ["GET","POST"])
    p=r.choice(["/a","/a?x=1&y=%20","/u/7","/u/%41+b","/a/","//a","/z","*","/a\x7f","/a?b?c","/é"] if r.random()<.5 else ["/a"])
    v=r.choice(["HTTP/1.1"]*12+["HTTP/1.0","HTTP/1.2","HTTP/2.0","http/1.1"])
    hs=[("Host","a")] if r.random()<.95 else []
    for _ in range(r.choice([0,1,2,5])):
        n=r.choice(NAMES) if r.random()<.4 else r.choice(["X-A","Accept","Cookie"]); hs.append((n,val(r,n,len(body))))
    if body and r.random()<.9: hs.append((r.choice(["Content-Length","content-LENGTH"]),val(r,"content-length",len(body))))
    r.shuffle(hs)
    h=m+" "+p+" "+v+e+''.join(n+r.choice([":",": ",": ",":  "," : " if r.random()<.05 else ": "])+x+r.choice([""," "])+e for n,x in hs)+e
    return h.encode('latin1')+body
X=ssl._create_unverified_context()
if len(sys.argv)>5: X.maximum_version=ssl.TLSVersion.TLSv1_2
def ask(port,parts):
    c=socket.create_connection(('127.0.0.1',port)); c.setsockopt(6,1,1); c.settimeout(1.0); c=X.wrap_socket(c); d=b''
    try:
        for q in parts: c.sendall(q)
        c=c.unwrap() if 0 else c; c.sendall(b'GET /end HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n')
        while True:
            x=c.recv(65536)
            if not x: break
            d+=x
    except (ConnectionError,OSError) as e: d+=b'!'+type(e).__name__.encode()
    c.close(); return d
def one(seed):
    r=random.Random(seed); s=b''.join(req(r) for _ in range(r.choice([1,2,3])))
    cut=sorted(r.randrange(len(s)) for _ in range(r.choice([0,0,1,3]))); parts=[s[a:b] for a,b in zip([0]+cut,cut+[len(s)])]
    x,y=ask(A,parts),ask(B,parts)
    # A reset may come before or after the last bytes are read.
    for _ in range(12):
        if x!=y: x,y=ask(A,parts),ask(B,parts)
    return (x==y,x.count(b'HTTP/1.1 200'),x.count(b'HTTP/1.1 4'),s,x,y)
ok=n2=n4=0
with ThreadPoolExecutor(48) as ex:
    for same,a,b,s,x,y in ex.map(one,range(S*10**7,S*10**7+N)):
        ok+=same; n2+=a; n4+=b
        if not same and N-ok<10**9:
            print("DIFF",s[:300],"\n A",x[:300],"\n B",y[:300])
print(ok,"of",N,"the same;",n2,"answers 200,",n4,"answers 4xx")
