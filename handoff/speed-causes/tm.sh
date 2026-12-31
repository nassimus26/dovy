#!/bin/bash
# tm.sh NAME DIR SIZE [runs]: median user+sys seconds of Dovy (wx compiler) and C at full size, runs interleaved
n=$1; d=/home/user/bench/bench/$2; s=$3; r=${4:-11}
w=/tmp/tm/$n; rm -rf $w; mkdir -p $w
src=$d/main.dovy; [ -f $d/best.dovy ] && src=$d/best.dovy
sed -E "0,/const SIZE: Int = [0-9]+/s//const SIZE: Int = $s/" $src > $w/main.dovy
PATH=/opt/bench-clang/bin:$PATH ${DOVY:-/home/user/wx/target/release/dovy} build --release --cpu x86-64-v3 $w/main.dovy -o $w/dovy | grep -v Built
c=$d/reference.c; [ -f $d/best.c ] && c=$d/best.c
/opt/bench-clang/bin/clang -O3 -march=x86-64-v3 -o $w/c $c -lm -lpthread
python3 - $w $s $r <<'P'
import sys,subprocess,resource,statistics,time,os
w,s,r=sys.argv[1],sys.argv[2],int(sys.argv[3])
t={'dovy':[], 'c':[]}; wall={'dovy':[], 'c':[]}
for i in range(r):
    for k,cmd in (('dovy',[w+'/dovy']),('c',[w+'/c',s])):
        a=resource.getrusage(resource.RUSAGE_CHILDREN); t0=time.time()
        subprocess.run(cmd,stdout=subprocess.DEVNULL)
        b=resource.getrusage(resource.RUSAGE_CHILDREN)
        t[k].append(b.ru_utime-a.ru_utime+b.ru_stime-a.ru_stime); wall[k].append(time.time()-t0)
m={k:statistics.median(v) for k,v in t.items()}; mn={k:min(v) for k,v in t.items()}
print(f"{os.path.basename(w):14s} cpu median dovy {m['dovy']*1000:.0f} ms  c {m['c']*1000:.0f} ms  c/dovy {m['c']/m['dovy']:.2f}   best dovy {mn['dovy']*1000:.0f} c {mn['c']*1000:.0f}")
P
