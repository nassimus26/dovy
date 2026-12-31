#!/bin/bash
# cyc.sh BIN|pg CLIENTS [LINES] [COMMAND FILTER]: the raw time line of a few commits: system calls, wakes and switches
PERF=$(ls /usr/lib/linux-tools*/perf | head -1)
if [ $1 = pg ]; then ./srv2.sh pg; else ./srv2.sh dovy bin/$1; fi
psql -h 127.0.0.1 -U postgres -qc "create table g (id bigserial primary key, who bigint, v text); create index g_who on g (who)"
taskset -c 2-3 pgbench -M prepared -n -h 127.0.0.1 -U postgres -c $2 -j 2 -T 3 -f s-ins.sql postgres > cyc.o 2>&1 &
sleep 1.5
$PERF record -q -o cyc.perf -a -e raw_syscalls:sys_enter,raw_syscalls:sys_exit,sched:sched_switch,sched:sched_waking -- sleep 0.05 >/dev/null 2>&1; wait %1
$PERF script -i cyc.perf -F comm,tid,cpu,time,event,trace 2>/dev/null > cyc.txt
./srv2.sh none
grep -v "^ *perf \|prev_comm=perf " cyc.txt | tail -2000 | head -${3:-120} | sed "s@raw_syscalls:@@; s@sched:@@; s@prev_prio=[0-9]* @@; s@next_prio.*@@; s@prio=[0-9]* @@" | cut -c1-145
