#!/bin/sh
# run.sh COMPILER [--release]: records the program 100 times, replays each, and
# says how many replays do not reach the end.
cd "$(dirname "$0")" || exit 2
bad=0
for i in $(seq 100); do
    "$1" run $2 --record t.dovytrace t.dovy >/dev/null 2>&1
    "$1" replay $2 t.dovytrace >/dev/null 2>t.err || { bad=$((bad + 1)); grep diverged t.err; }
done
echo "$bad of 100 replays diverged"
rm -f t.dovytrace t.dovytrace.key t.err
