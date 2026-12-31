"""p.py PATH PAIRS name=bin name=bin [..]: 0.8 s slices in turn, ratio of each to the first in the same round (median, quartiles)"""
import subprocess,sys,os,re,time,statistics as st
path,N=sys.argv[1],int(sys.argv[2]); bins=[a.split('=',1) for a in sys.argv[3:]]; P=[]
for i,(n,b) in enumerate(bins):
    P.append(subprocess.Popen(['taskset','-c',os.environ.get('CORES','0'),b],env=dict(os.environ,PORT=str(18300+i),DB_PORT='15433'),stderr=subprocess.DEVNULL,stdout=subprocess.DEVNULL))
time.sleep(.7)
cpu=lambda p:[int(x) for x in open(f'/proc/{p.pid}/stat').read().rsplit(')',1)[1].split()[11:13]]
def load(i,s='1s'):
    a=cpu(P[i]); t=subprocess.run(['taskset','-c',os.environ.get('WC','3'),'wrk','-t',os.environ.get('WT','1'),'-c',os.environ.get('USERS','64'),'-d',s,*(['-H',os.environ['HDR']] if 'HDR' in os.environ else []),f'https://127.0.0.1:{18300+i}{path}'],capture_output=True,text=True).stdout; b=cpu(P[i])
    n=int(re.search(r'(\d+) requests in',t)[1]); return float(re.search(r'Requests/sec:\s+([\d.]+)',t)[1]),(b[0]-a[0])*1e4/n,(b[1]-a[1])*1e4/n
try:
    for i in range(len(bins)): load(i)
    R=[[] for _ in bins]
    for r in range(N):
        o=list(range(len(bins))); o=o[r%len(o):]+o[:r%len(o)]
        for i in o: R[i].append(load(i))
finally:
    for p in P: p.kill()
for i,(n,_) in enumerate(bins):
    q=sorted(a[0]/b[0] for a,b in zip(R[i],R[0])); print(f"{n:6} {st.median(x[0] for x in R[i]):>9,.0f}/s best {max(x[0] for x in R[i]):>9,.0f}  ratio {st.median(q):.3f} [{q[len(q)//4]:.3f} {q[3*len(q)//4]:.3f}]  user {st.median(x[1] for x in R[i]):.2f} sys {st.median(x[2] for x in R[i]):.2f} us")
