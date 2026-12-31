# From cyc.txt: how often 0, 1, 2 server cores are busy, by what is under way
import re,collections
busy={0:0,1:0};pend=0;sync=0;ans=0;tp=None;T=collections.Counter();beg={}
out=0
for l in open('/tmp/w/cyc.txt'):
    m=re.match(r'\s*(.+?)\s+(\d+)\s+\[(\d+)\]\s+([\d.]+):\s+(\S+):\s*(.*)',l)
    if not m: continue
    comm,tid,cpu,t,e,x=m[1],m[2],int(m[3]),float(m[4])*1e6,m[5],m[6]
    if tp: T[(busy[0]+busy[1],'req' if pend>0 else 'none','sync' if sync>0 else '-')]+=t-tp
    tp=t
    if 'switch' in e:
        q=re.search(r'next_pid=(\d+)',x)
        if cpu<2 and q: busy[cpu]=0 if q[1]=='0' else 1
    elif 'enter' in e:
        q=re.match(r'NR (\d+)',x)
        if q: beg[tid]=q[1]
        if q and q[1]=='75': sync+=1
        if q and q[1]=='44' and comm=='pgbench': pend+=1
    elif 'exit' in e:
        q=re.match(r'NR (\d+) = (-?\d+)',x)
        if not q: continue
        if q[1]=='75': sync=max(0,sync-1)
        if q[1]=='45' and comm not in('pgbench','perf') and int(q[2])>0: pend=max(0,pend-1)
S=sum(T.values())
for k,v in sorted(T.items()): print('cores busy',k[0],'| requests waiting' if k[1]=='req' else '| none waiting    ','| syncing' if k[2]=='sync' else '| no sync',f'{v/S*100:.0f}%')
