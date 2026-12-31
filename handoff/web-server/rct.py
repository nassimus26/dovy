"""rct.py BIN CASE [N]: instructions a request of the realistic cases"""
import subprocess,sys,time,collections,signal,os
b,case=sys.argv[1:3]; base=19000+hash(case+str(os.getpid()))%800; ps=[]
def rd(f):
    c=collections.Counter(); fn=None
    for l in open(f):
        if l.startswith('fn='): fn=l[3:].strip()
        elif l[0].isdigit(): c[fn]+=int(l.split()[1])
    return c
for k,n in enumerate((50,150)):
    ps.append((n,subprocess.Popen(['valgrind','--tool=cachegrind','--cache-sim=no',f'--cachegrind-out-file=/tmp/rct.{case}.{n}','--main-stacksize=8000000',b],env=dict(os.environ,PORT=str(base+k)),stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL),base+k))
time.sleep(5)
cs=[subprocess.Popen(['python3','/tmp/realtls.py',str(p),case,str(n)]) for n,_,p in ps]
for c in cs: c.wait(timeout=100)
time.sleep(.3)
for _,p,_ in ps: p.send_signal(signal.SIGTERM)
for _,p,_ in ps: p.wait(timeout=30)
x,y=rd(f'/tmp/rct.{case}.50'),rd(f'/tmp/rct.{case}.150'); d={k:(y[k]-x[k])/4000 for k in y}
print(case,'total',round(sum(d.values())))
for k,v in sorted(d.items(),key=lambda z:-z[1])[:int(sys.argv[3]) if len(sys.argv)>3 else 14]: print(f'{v:6.0f} {k[:90]}')
