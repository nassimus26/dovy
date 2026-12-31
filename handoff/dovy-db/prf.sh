#!/bin/bash
# prf.sh BIN SCRIPT CLIENTS: processor time by function (no call graph) and by thread, and callers in cyc graph file
PERF=$(ls /usr/lib/linux-tools*/perf | head -1)
./srv2.sh dovy bin/$1; P=$(cat srv2.pid)
psql -h 127.0.0.1 -U postgres -qc "create table g (id bigserial primary key, who bigint, v text); create index g_who on g (who)"
python3 -c "
for b in range(120): print('insert into g (who, v) values '+','.join(f\"({(b*500+i)*7919%20000}, 'row {b*500+i} of the table')\" for i in range(500))+';')" | psql -h 127.0.0.1 -U postgres -q
taskset -c 2-3 pgbench -M ${M:-prepared} -n -h 127.0.0.1 -U postgres -c $3 -j 2 -T 7 -f s-$2.sql postgres > prf.o 2>&1 &
sleep 2; $PERF record -q -o prf.perf -e cpu-clock -F 1999 --call-graph fp -p $P -- sleep 4 >/dev/null 2>&1; wait %1; grep ^tps prf.o; ./srv2.sh none
$PERF report -i prf.perf --no-children -g none -s sym --percent-limit 0.55 2>/dev/null | grep -v "^#\|^$" | cut -c1-120 | head -${4:-80}
$PERF report -i prf.perf --no-children -g none -s tid 2>/dev/null | grep -v "^#\|^$" | head -6
