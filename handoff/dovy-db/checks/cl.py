import socket,struct,sys,os
DB=os.environ.get("PGDB","") .encode()
class C:
    def __init__(s,port):
        s.p=port; s.open()
    def open(s):
        s.k=socket.create_connection(("127.0.0.1",s.p)); s.k.settimeout(4); s.b=b""
        m=struct.pack("!i",196608)+b"user\0postgres\0"+(b"database\0"+DB+b"\0" if DB and s.p==5544 else b"")+b"\0"; s.k.sendall(struct.pack("!i",len(m)+4)+m); s.till()
    def msg(s):
        while len(s.b)<5 or len(s.b)<1+struct.unpack("!i",s.b[1:5])[0]:
            d=s.k.recv(65536)
            if not d: raise EOFError
            s.b+=d
        n=1+struct.unpack("!i",s.b[1:5])[0]; r=s.b[:1],s.b[5:n]; s.b=s.b[n:]; return r
    def till(s):
        out=[]
        while True:
            k,b=s.msg()
            if k==b"E":
                f=dict((x[:1],x[1:].decode()) for x in b.split(b"\0") if x); out.append("ERR %s %s"%(f[b"C"],f[b"M"]))
            elif k==b"D":
                n=struct.unpack("!h",b[:2])[0]; at=2; r=[]
                for _ in range(n):
                    l=struct.unpack("!i",b[at:at+4])[0]; at+=4
                    if l<0: r.append("null")
                    else: r.append(b[at:at+l].decode()); at+=l
                out.append("|".join(r))
            elif k==b"C": out.append("["+b[:-1].decode()+"]")
            elif k==b"Z": return " ".join(out)+" "+b.decode()
    def m(s,k,b): return k+struct.pack("!i",len(b)+4)+b
    def safe(s,f):
        try: return f()
        except socket.timeout: s.open(); return "WAITS"
        except (EOFError,ConnectionError): s.open(); return "CLOSED"
    def q(s,t):
        def f(): s.k.sendall(s.m(b"Q",t.encode()+b"\0")); return s.till()
        return s.safe(f)
    def x(s,*ts):
        def f():
            o=b""
            for t in ts:
                o+=s.m(b"P",b"\0"+t.encode()+b"\0\0\0")+s.m(b"B",b"\0\0\0\0\0\0\0\0")+s.m(b"D",b"P\0")+s.m(b"E",b"\0\0\0\0\0")
            s.k.sendall(o+s.m(b"S",b"")); return s.till()
        return s.safe(f)
