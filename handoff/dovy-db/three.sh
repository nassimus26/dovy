#!/bin/bash
# three.sh BIN1 BIN2 BIN3 -- CMD : three nodes on 5451..5453, run CMD, stop them
B=($1 $2 $3); shift 4; R=$(mktemp -d /tmp/three-XXXX); PS=()
for i in 0 1 2; do
 /tmp/w/bin/${B[$i]} --data $R/$i --listen 127.0.0.1:545$((i+1)) --node-id $((i+1)) --cluster 127.0.0.1:546$((i+1)) --nodes 3 --trust $([ $i -gt 0 ] && echo --seeds 127.0.0.1:5461) >> $R/log 2>&1 & PS+=($!); sleep 1; done; sleep 3
"$@"; kill -9 ${PS[@]}; wait 2>/dev/null; rm -rf $R
