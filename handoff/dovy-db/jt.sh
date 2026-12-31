#!/bin/bash
# jt.sh ROUNDS SUITES... : r0 and w4 in turns on fresh servers
n=$1; shift
for r in $(seq $n); do for s in "$@"; do for b in r0 w4; do ./srv2.sh dovy bin/$b
case $s in bm25|plain) taskset -c 2-3 timeout 60 python3 load.py $s;; *) taskset -c 2-3 timeout 40 bin/jobs_bench $s dovydb 127.0.0.1 5432 2;; esac 2>&1 | grep -v "^ *$" | head -${L:-3} | cut -c1-190 | sed "s/^/$s $b /"; done; done; done; ./srv2.sh none
