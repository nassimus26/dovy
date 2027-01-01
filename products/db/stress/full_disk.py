# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""A cluster whose disks are full for a while.

    python3 full_disk.py DOVY_DB NODES [SECONDS]

Three nodes run as processes, each with its data on a small tmpfs (Linux,
as root), while clients write. The disks of NODES (from 0: `1,2`) are full
for the seconds given. Then every node must serve again, and none may lack
a row that was acknowledged.
"""
import sys,time,tempfile,socket,subprocess,shutil,psycopg,os,threading
exe=sys.argv[1]; which=[int(x) for x in sys.argv[2].split(",")]; secs=float(sys.argv[3]) if len(sys.argv)>3 else 6
root=tempfile.mkdtemp(prefix="full-")
def port():
    s=socket.socket(); s.bind(("127.0.0.1",0)); p=s.getsockname()[1]; s.close(); return p
pg=[port() for _ in range(3)]; cl=[port() for _ in range(3)]; ps=[]
for i in range(3):
    d=f"{root}/{i}"; os.mkdir(d); subprocess.check_call(["mount","-t","tmpfs","-o","size=200m","tmpfs",d])
    ps.append(subprocess.Popen([exe,"--data",d+"/d","--listen",f"127.0.0.1:{pg[i]}","--node-id",str(i+1),"--cluster",f"127.0.0.1:{cl[i]}","--seeds",f"127.0.0.1:{cl[0]}","--nodes","3"],stdout=open(f"{root}/{i}.log","a"),stderr=subprocess.STDOUT)); time.sleep(1)
def con(i): return psycopg.connect(host="127.0.0.1",port=pg[i],user="dovy",dbname="dovy",autocommit=True,connect_timeout=3)
time.sleep(4); acked=set(); last=[0]*3; stop=False; errs={}
with con(0) as c: c.execute("create table t (n bigint primary key, v text)")
def w(k):
    n=k; c=None
    while not stop:
        i=(k+n//30)%3
        try:
            c=c or con(i)
            c.execute("set statement_timeout='3s'") if n<30 else None
            c.execute(f"insert into t values ({n},'{'x'*3000}')"); acked.add(n); last[k%3]=time.time()
        except psycopg.Error as e:
            errs[str(e)[:70]]=errs.get(str(e)[:70],0)+1
            try: c and c.close()
            except Exception: pass
            c=None; time.sleep(.1)
        n+=30
ts=[threading.Thread(target=w,args=(k,)) for k in range(6)]; [t.start() for t in ts]
def fill(d):
    try:
        with open(d+"/ballast","ab",0) as f:
            while True: f.write(b"\0"*4096)
    except OSError: pass
time.sleep(3); n0=len(acked); print("before",n0)
end=time.time()+secs
while time.time()<end:
    for i in which: fill(f"{root}/{i}")
    time.sleep(.01)
print("while full",len(acked)-n0); n1=len(acked)
for i in which: os.remove(f"{root}/{i}/ballast")
t0=time.time(); ok=True
for i in range(3):
    while True:
        try:
            with con(i) as c: c.execute("set statement_timeout='3s'"); c.execute(f"insert into t values ({10**9+i},'')"); print("node",i,"serves after",round(time.time()-t0,1)); break
        except psycopg.Error as e:
            if time.time()-t0>40: print("node",i,"NEVER",str(e)[:100]); ok=False; break
            time.sleep(.2)
time.sleep(2); stop=True; [t.join() for t in ts]; print("after",len(acked)-n1, errs)
if ok:
    time.sleep(1)
    for i in range(3):
        with con(i) as c: got={r[0] for r in c.execute("select n from t")}; print("node",i,"lost",len(acked-got)); ok=ok and not acked-got
print("PASS" if ok else "FAIL")
for i in range(3): ps[i].kill(); ps[i].wait(); os.system(f"grep -v 'listening\\|waiting for 3' {root}/{i}.log | sort | uniq -c | head -5; umount {root}/{i}")
shutil.rmtree(root,True)
