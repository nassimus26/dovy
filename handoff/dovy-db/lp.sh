#!/bin/bash
# lp.sh BIN N : profile of N loads
./srv2.sh dovy bin/$1; /usr/lib/linux-tools-6.8.0-163/perf record -q -F 4000 -p $(cat srv2.pid) -o lp-$1.perf >/dev/null 2>&1 & 
sleep 3.5; for i in $(seq $2); do taskset -c 2-3 python3 load.py plain; done | awk '{s+=$NF} END{print s/NR}'
kill -INT $(pgrep -f "lp-$1.perf"); sleep 1.5; ./srv2.sh none; /usr/lib/linux-tools-6.8.0-163/perf script -i lp-$1.perf -F ip,sym 2>/dev/null | grep -v "^$" | awk 'NF>1{sub(/^ *[0-9a-f]+ /,"");print}' | sort | uniq -c | sort -rn > lp-$1.txt
