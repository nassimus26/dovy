#!/bin/bash
# lt.sh ROUNDS SUITE BIN... : loads in turns, middle of each
n=$1 s=$2; shift 2; : > lt.txt
for r in $(seq $n); do for b in "$@"; do ./srv2.sh dovy bin/$b; echo "$b $(taskset -c 2-3 timeout 60 python3 load.py $s | awk '{print $NF}') $(awk '{print $14+$15}' /proc/$(cat srv2.pid)/stat)" >> lt.txt; done; done; ./srv2.sh none
python3 - <<'P'
import collections,statistics as S
d=collections.defaultdict(list)
for l in open('/tmp/w/lt.txt'):
    a=l.split(); d[a[0]].append((float(a[1]),int(a[2])))
for b,v in d.items(): print(b,int(S.median(x for x,_ in v)),'cpu ticks',S.median(y for _,y in v),sorted(int(x) for x,_ in v))
P
