# bench_run.py ROUNDS TAGS [names]: least cpu time of each build, after the c one
import subprocess,os,sys,json
O=os.path.abspath(os.environ['OUT'])+'/'; R=int(sys.argv[1]); tags=sys.argv[2].split(','); S=json.load(open(O+'sizes.json')); only=sys.argv[3:]; rows=[]
def t(x,n):
    p=subprocess.Popen([x,str(S[n])],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,cwd=O+'src-'+n+'-'+tags[-1]); _,_,u=os.wait4(p.pid,0); return u.ru_utime+u.ru_stime
for n in S:
    if only and n not in only: continue
    xs=[O+'%s.c'%n]+[O+'src-%s-%s/main'%(n,g) for g in tags]
    if not all(map(os.path.exists,xs)): print('no',n); continue
    m=[9e9]*len(xs)
    for i in range(R):
        for j,x in enumerate(xs): m[j]=min(m[j],t(x,n))
    rows.append((m[-1]/m[0],n,m))
for r in sorted(rows,reverse=True): print("%-16s "%r[1]+" ".join("%.3f"%v for v in r[2])+"  /C %.2f"%r[0])
import math; print("mean /C %.3f"%math.exp(sum(math.log(r[0]) for r in rows)/len(rows)))
