#!/bin/bash
# Start dovy-broker for run.sh: `dovy.sh 1 [FLAGS]` one node on
# 127.0.0.1:9101, `dovy.sh 3` three nodes on 9101-9103 (cluster ports
# 7101-7103), data in /tmp/dbench. `dovy.sh stop` stops them. DOVY_BROKER
# names the binary (`dovy build -o` in products/broker/server).
set -e
B=${DOVY_BROKER:-${DOVY_STREAM:-/tmp/dovy-broker}}
if [ "$1" = stop ]; then
  # SIGTERM: each node hands its leadership to the others and stops in
  # order (up to --drain-timeout); wait for that, then make sure.
  pkill -f "^$B --data /tmp/dbench" || true
  for i in $(seq 1 40); do
    pgrep -f "^$B --data /tmp/dbench" > /dev/null || exit 0
    sleep 1
  done
  pkill -9 -f "^$B --data /tmp/dbench" || true
  exit 0
fi
N=$1
shift
rm -rf /tmp/dbench && mkdir -p /tmp/dbench
if [ "$N" = 1 ]; then
  setsid $B --data /tmp/dbench/d1 --listen 127.0.0.1:9101 --no-auto-create "$@" > /tmp/dbench/n1.log 2>&1 &
else
  for i in $(seq 1 $N); do
    seeds=""
    [ $i -gt 1 ] && seeds="--seeds 127.0.0.1:7101"
    setsid $B --data /tmp/dbench/d$i --listen 127.0.0.1:910$i --node-id $i --cluster 127.0.0.1:710$i --nodes $N $seeds --no-auto-create "$@" > /tmp/dbench/n$i.log 2>&1 &
    sleep 0.5
  done
fi
sleep 8
