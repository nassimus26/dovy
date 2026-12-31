"""roll_stream.py OLD NEW SECONDS PORT [KILL] : three nodes start on OLD; every few seconds one is stopped (SIGTERM, or SIGKILL with KILL) and comes back on the other version; an idempotent producer writes all along. Every acknowledged record must read back once, in order."""
import sys,subprocess,time,os,shutil,tempfile,threading,random
from confluent_kafka import Producer,Consumer,TopicPartition
from confluent_kafka.admin import AdminClient,NewTopic
O,N,S,P=sys.argv[1],sys.argv[2],int(sys.argv[3]),int(sys.argv[4]); KILL=len(sys.argv)>5; rnd=random.Random(P)
D=tempfile.mkdtemp(prefix='rolls',dir='/tmp'); ps={}; ver={}
def st(i,b):
    ks=[k for k in (1,2,3) if k!=i and not (len(ps)<3 and k>i)]
    ps[i]=subprocess.Popen([b,'--data',f'{D}/d{i}','--listen',f'127.0.0.1:{P+i}','--node-id',str(i),'--cluster',f'127.0.0.1:{P+100+i}','--nodes','3']+(['--seeds',','.join(f'127.0.0.1:{P+100+j}' for j in ks)] if ks else []),stdout=open(f'{D}/n{i}','a'),stderr=-2); ver[i]=b
for i in (1,2,3): st(i,O); time.sleep(3)
B=','.join(f'127.0.0.1:{P+i}' for i in (1,2,3)); ad=AdminClient({'bootstrap.servers':B,'log_level':0}); ad.create_topics([NewTopic('t',4,3)])['t'].result(30); time.sleep(2)
acked=[[] for _ in range(4)]; err=[0]; stop=False
def cb(e,m):
    if e: err[0]+=1
    else: acked[m.partition()].append(int(m.value()[:12]))
p=Producer({'bootstrap.servers':B,'enable.idempotence':True,'linger.ms':5,'message.timeout.ms':120000,'log_level':0})
def w():
    n=0
    while not stop:
        try: p.produce('t',b'%012d'%n+b'x'*88,partition=n%4,callback=cb); n+=1
        except BufferError: p.poll(.05)
        p.poll(0)
        if n%50==0: time.sleep(.01)
t=threading.Thread(target=w); t.start(); end=time.time()+S; k=0
while time.time()<end:
    time.sleep(4); i=k%3+1; k+=1; q=ps[i]; b=time.time(); (q.kill if KILL else q.terminate)(); q.wait(60); down=time.time()-b; st(i,N if ver[i]==O else O)
    c0=sum(map(len,acked)); time.sleep(4); print(f'node {i} -> {"new" if ver[i]==N else "old"} stopped in {down:.1f} s; acked {sum(map(len,acked))} (+{sum(map(len,acked))-c0} in 4 s), errors {err[0]}, up {[q.poll() for q in ps.values()]}',flush=True)
stop=True; t.join(); left=p.flush(130); print('changes',k,'acked',sum(map(len,acked)),'errors',err[0],'left',left)
c=Consumer({'bootstrap.servers':B,'group.id':'g','enable.auto.commit':False,'auto.offset.reset':'earliest','log_level':0}); c.assign([TopicPartition('t',x,0) for x in range(4)]); got=[[] for _ in range(4)]; last=time.time(); need=sum(map(len,acked))
while time.time()-last<15 and sum(map(len,got))<need+err[0]:
    for m in c.consume(5000,1):
        if not m.error(): got[m.partition()].append(int(m.value()[:12])); last=time.time()
bad=0
for x in range(4):
    a,g=set(acked[x]),got[x]; lost=len(a-set(g)); dup=len(g)-len(set(g)); dis=sum(1 for u,v in zip(g,g[1:]) if v<=u); bad+=lost+dup+dis; print('partition',x,'acked',len(a),'read',len(g),'lost',lost,'twice',dup,'out of order',dis)
[q.kill() for q in ps.values()]; [q.wait() for q in ps.values()]
if not bad: shutil.rmtree(D)
else: print('kept',D)
print('PASS' if not bad and need else 'FAIL'); sys.exit(bool(bad or not need))
