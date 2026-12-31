import subprocess,random,time,threading,sys,os,tempfile,collections
D=sys.argv[1]; T=float(sys.argv[2]); W=int(sys.argv[3]); only=sys.argv[4:]
S="/home/user/w60/tests/conformance/run/"
names=[n for n in open("/tmp/tw/all").read().split() if (n!="tls_between" or only) and os.path.exists(f"{D}/{n}.bin") and (not only or n in only)]
bad=collections.Counter(); runs=collections.Counter(); end=time.time()+T; L=threading.Lock(); k=[0]
random.shuffle(names)
def one(w):
    while time.time()<end:
        with L: n=names[k[0]%len(names)]; k[0]+=1
        with tempfile.TemporaryDirectory() as t:
            e=dict(os.environ); 
            if random.random()<.3: e["DOVY_CHECK_LEAKS"]="1"
            i=open(S+n+".in") if os.path.exists(S+n+".in") else subprocess.DEVNULL
            try:
                r=subprocess.run([f"{D}/{n}.bin"],stdin=i,capture_output=True,cwd=t,env=e,timeout=60); c=r.returncode; o=r.stdout; x=r.stderr
            except subprocess.TimeoutExpired as z: c="hang"; o=z.stdout or b""; x=z.stderr or b""
        with L:
            runs[n]+=1
            if o!=open(S+n+".out","rb").read():
                bad[n]+=1; open(f"/tmp/tw/bad.{os.path.basename(D)}.{n}.{bad[n]}","wb").write(f"{c}\n".encode()+o+b"\n--err\n"+x)
ts=[threading.Thread(target=one,args=(w,)) for w in range(W)]; [t.start() for t in ts]; [t.join() for t in ts]
print("runs",sum(runs.values()),"programs",len(runs),"bad",{n:(bad[n],runs[n]) for n in bad})
