#!/bin/bash
# abs.sh NAME DIR SIZE ABL : small build with ablations into outs/NAME/dovy-ABL (ABL "base" = none)
n=$1; d=/home/user/bench/bench/$2; s=$3; a=$4
w=/tmp/absw/$n-$a; rm -rf $w; mkdir -p $w outs/$n
src=$d/main.dovy; [ -f $d/best.dovy ] && src=$d/best.dovy
sed -E "0,/const SIZE: Int = [0-9]+/s//const SIZE: Int = $s/" $src > $w/main.dovy
[ "$a" = base ] && a2= || a2=$a
case ",$a," in *,wx,*) DOVY=/home/user/wx/target/release/dovy;; esac
case ",$a," in *,jn,*) DOVY=/home/user/wj/target/release/dovy;; esac
case ",$a," in *,rt,*) export RT=/home/user/lab/rt/x86_64-unknown-linux-gnu/release/libdovy_runtime.a;; *) unset RT;; esac
DOVY_LINKER=/home/user/lab/abl/cc DOVY_CLANG=/home/user/lab/abl/clang ABL=$a2 ${DOVY:-/home/user/wj/target/release/dovy} build --release --cpu x86-64-v3 $w/main.dovy -o $w/dovy 2>&1 | grep -v '^Built' | head -5
cp $w/dovy outs/$n/dovy-$a 2>/dev/null
c=$d/reference.c; [ -f $d/best.c ] && c=$d/best.c
[ -f outs/$n/c ] || /opt/bench-clang/bin/clang -O3 -march=x86-64-v3 -o outs/$n/c $c -lm -lpthread
