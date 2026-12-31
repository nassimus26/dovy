import re,sys
L=[l for l in open('/tmp/w/cyc.txt') if not re.match(r'\s*perf|.*prev_comm=perf|\s*sleep',l)]
a=len(L)//2;L=L[a:a+int(sys.argv[1])]
N={'44':'send','45':'recv','75':'SYNC','18':'write','202':'futex','232':'epwait','271':'ppoll','332':'statx'}
for l in L:
    m=re.match(r'\s*(.+?)\s+(\d+)\s+\[(\d+)\]\s+\d+\.(\d+):\s+(\S+):\s*(.*)',l)
    c,t,cpu,ts,e,x=m.groups()
    if 'enter' in e:
        q=re.match(r'NR (\d+) \((\w+), (\w+), \w+, (\w+)',x)
        if not q: continue
        k=N.get(q[1],q[1]); s=f'{k} {q[2][-3:]} {q[3][-2:] if k=="futex" else q[4] if k=="epwait" else ""}'
    elif 'exit' in e:
        q=re.match(r'NR (\d+) = (-?\d+)',x); s=f'  ={N.get(q[1],q[1])} {q[2]}'
    elif 'waking' in e: s='  wakes '+re.search(r'pid=(\d+)',x)[1]
    else:
        q=re.search(r'prev_pid=(\d+) .*prev_state=(\S+).*next_pid=(\d+)',x); s=f'--{q[1]}{q[2]}->{q[3]}'
    print(ts,'                '*int(cpu),('pg' if c=='pgbench' else t),s)
