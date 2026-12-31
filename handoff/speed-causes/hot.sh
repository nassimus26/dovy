#!/bin/bash
# hot.sh BINARY [min]: instructions of the binary that ran at least `min` times, with counts (callgrind)
b=$1; min=${2:-500000}
valgrind --tool=callgrind --dump-instr=yes --callgrind-out-file=/tmp/hot.out $b $3 >/dev/null 2>&1
objdump -d --no-show-raw-insn $b > /tmp/hot.s
python3 - $min <<'P'
import re,sys
mn=int(sys.argv[1]); cost={}; cur=0; infile=False
for line in open('/tmp/hot.out'):
    if line.startswith(('fn=','cfn=','calls=','ob=','cob=','fl=','fi=','fe=','cfi=','cfl=')):
        skip = line.startswith('calls=')
        nxt = skip
        continue
    m=re.match(r'^(0x[0-9a-f]+|\+\d+|-\d+|\*) (\S+) (\d+)',line)
    if not m: continue
    a=m.group(1)
    if a.startswith('0x'): cur=int(a,16)
    elif a[0]=='+': cur+=int(a[1:])
    elif a[0]=='-': cur-=int(a[1:])
    cost[cur]=max(cost.get(cur,0),int(m.group(3)))
lines=[]
for l in open('/tmp/hot.s'):
    m=re.match(r'\s+([0-9a-f]+):\s+(.*)',l)
    if m: lines.append((int(m.group(1),16),m.group(2)))
offs={}
for off in (0x108000,0,0x400000):
    offs[off]=sum(1 for a,_ in lines if cost.get(a+off,0)>=mn)
off=max(offs,key=offs.get)
prev=None
for i,(a,t) in enumerate(lines):
    c=cost.get(a+off,0)
    if c>=mn:
        if prev is not None and i!=prev+1: print('   ...')
        print(f"{c:>10} {a:x}: {t[:72]}"); prev=i
P
