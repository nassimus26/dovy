#!/usr/bin/env python3
"""cmp.py [-s SCRIPT] [-c CLIENTS] [-r ROUNDS] [-t SECS] NAME[:VAR=V,...] ... | pg
Servers side by side on ports of their own, cores 0-1, measured in turns: middle rate, spread, server cpu per answer (us)."""
import sys,os,subprocess as sp,time,statistics as st,signal,shutil,re
a=sys.argv[1:];o={'-s':'ins','-c':'16','-r':'9','-t':'1.5','-M':'prepared'}
while a and a[0] in o: o[a[0]]=a[1];a=a[2:]
LOAD="create table g (id bigserial primary key, who bigint, v text); create index g_who on g (who); create table h (id bigint primary key, n bigint); insert into h values (1,0);"+"".join("insert into g (who, v) values "+",".join(f"({(b*500+i)*7919%20000}, 'row {b*500+i} of the table')" for i in range(500))+";" for b in range(120))
for n in a:
    if not n.startswith('pg') and not os.path.exists('/tmp/w/bin/'+n.partition(':')[0]): sys.exit('no '+n)
signal.signal(signal.SIGTERM,lambda *x: sys.exit(1))
ps={};port=5441
def busy():
    v=[x.split() for x in open('/proc/stat') if x[:4] in('cpu0','cpu1')]
    return sum(int(x[1])+int(x[2])+int(x[3])+int(x[6])+int(x[7]) for x in v)*10000, sum(int(x[8]) for x in v)*10000
for n in a:
    b,_,env=n.partition(':'); e={**os.environ,'DOVY_THREADS':'2',**dict(x.split('=') for x in env.split(',') if x)}
    if b=='pg':
        sp.run(['docker','rm','-fv','pgy'],capture_output=True)
        sp.run(f'docker run -d --name pgy --network host --cpuset-cpus 0-1 -e POSTGRES_HOST_AUTH_METHOD=trust postgres:17 -c port={port} -c shared_buffers=512MB -c max_wal_size=4GB -c wal_buffers=16MB -c random_page_cost=1.1'.split(),capture_output=True); time.sleep(6); p=None
    else:
        d=f'/var/tmp/cmp{port}'; shutil.rmtree(d,ignore_errors=True)
        p=sp.Popen(['taskset','-c','0-1',f'/tmp/w/bin/{b}','--listen',f'127.0.0.1:{port}','--data',d,'--trust'],env=e,stdout=open(f'/tmp/w/cmp{port}.log','w'),stderr=sp.STDOUT,start_new_session=True); time.sleep(1.5)
    sp.run(['psql','-h','127.0.0.1','-p',str(port),'-U','postgres','-q'],input=LOAD,text=True)
    ps[n]=(p,port,[],[],[]);port+=1
time.sleep(2)
try:
    for r in range(int(o['-r'])):
        for n in (a if r%2==0 else a[::-1]):
            p,pt,rate,cpu,steal=ps[n]; b0,s0=busy()
            out=sp.run(f"taskset -c 2-3 pgbench -M {o['-M']} -n -h 127.0.0.1 -p {pt} -U postgres -c {o['-c']} -j 2 -T {int(float(o['-t'])+.5)} -f /tmp/w/s-{o['-s']}.sql postgres".split(),capture_output=True,text=True)
            b1,s1=busy(); m=re.search(r'tps = ([\d.]+)',out.stdout)
            if not m: print(out.stderr[-300:]);continue
            x=float(m[1]);k=int(re.search(r'actually processed: (\d+)',out.stdout)[1]); rate.append(x);cpu.append((b1-b0)/k);steal.append((s1-s0)/float(o['-t'])/2e4);time.sleep(.3)
    for n in a:
        _,_,r,c,s=ps[n]; q=st.median(x/y for x,y in zip(r,ps[a[0]][2])); print(f"{o['-s']} {o['-c']:>3} {n:28} {st.median(r):8.0f}/s = {q:4.2f} ({min(r):.0f} to {max(r):.0f})  cpu {st.median(c):5.1f} us  stolen {st.median(s):.1f}%")
finally:
    for n in a:
        p,pt,*_=ps[n]
        if p: p.kill();p.wait();shutil.rmtree(f'/var/tmp/cmp{pt}',ignore_errors=True)
        else: sp.run(['docker','rm','-fv','pgy'],capture_output=True)
