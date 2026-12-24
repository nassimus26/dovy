# Jobs, a cache and a counter: Dovy-DB and Dovy-Cache against PostgreSQL and Redis, 2026-12-24

Machine: Apple M5 Pro, Linux arm64 containers in one Docker 29.7.2 virtual machine, 4 CPUs for the server and 4 others for the client, one server at a time. Other work ran on the Mac meanwhile (load 5 to 11), so read the spread with the medians. PostgreSQL 17.11 and Redis 8.12.2 from their official images; `dovy-db`, `dovy-cache` and the client built in release mode from this branch (compiler 0.5.0). Every server has its default settings, but for PostgreSQL's `max_connections`; "Redis, every write synced" adds `appendonly yes`, `appendfsync always`. All use the client `bench/jobs/src/main.dovy`; `bench/jobs/run.sh` runs it. Medians of 3 runs of 5 s; the million jobs ran once. Dovy-DB's runs came after the others, with the merge fix the first million jobs led to. Dovy-Cache's queue and latency runs were made again later that day (below), with more other work on the Mac (load 12 to 17).

What is compared:

- **What a crash loses.** PostgreSQL, Dovy-DB and the synced Redis answer an added job or an exact increment once it is on disk. Redis by default, Dovy-Cache and windowed counters do not. PostgreSQL's cache is an unlogged table, which a crash empties; Dovy-DB's cache over SQL is an ordinary table, so each write is synced. In the program its writes are not waited for.
- **In the program**: Dovy-DB runs inside the client, which then has 4 CPUs for both.
- **The size** is PostgreSQL's table with its index, and all of Dovy-DB's files, its log included.

Where Dovy loses:

- **The cache over SQL**: 10,375 operations a second, an eighteenth of PostgreSQL's and Redis's. One fiber runs the engine and waits for each sync of the log, so reads wait behind writes. Later that day the log got a fiber of its own, which [doubled this figure](2026-12-24-log-sync-before-after-linux-arm64.md); the runs here came before it.
- **The queue**: Dovy-DB adds 29% and ends 31% of the jobs PostgreSQL does, for the same reason. A million jobs in batches: 10,794 a second against 113,676.
- **The queue on Dovy-Cache** is the slowest of all, 5,690 jobs ended a second, a thirteenth of the same scripts on Redis: each step is a Lua script, on an interpreter that walks the script's tree.
- **Latency** from an added job to its worker: 3.6 ms over SQL, against 0.8 ms on PostgreSQL and 0.4 ms on Redis.

Where Dovy wins:

- **A hot counter**, exact: 27,912 increments a second, 3.8 times PostgreSQL's. Windowed: 219,209, 30 times PostgreSQL's and as many as Redis.
- **A queue's size** after a million jobs: 15 MiB against 357. With a transaction open all along, 166 against 363: how much is left depends on when the last merge ran, from 15 to 170 MiB in the runs seen.
- **An open transaction** makes PostgreSQL's queue 3 times slower (113,676 to 36,774 jobs a second, a claim 10 to 90 ms). It does not slow Dovy-DB's.

## Dovy-Cache's scripts, before and after

Until that day Dovy-Cache made a new Lua interpreter for every script. Now a connection keeps one. Both servers were built with the same compiler and run in turn, 3 runs of 5 s each (`SUITES="queue latency" bench/jobs/run.sh dovycache`). The first runs, on a quieter machine, gave 1,897 jobs ended a second and a median latency of 580 us before the change.

| Suite | Measure | Before | Lowest to highest | After | Lowest to highest |
|---|---|---|---|---|---|
| latency | p50 | 886 us | 721 to 1,313 | 568 us | 548 to 640 |
| latency | p99 | 17,703 us | 9,062 to 24,346 | 2,029 us | 1,518 to 5,266 |
| queue | added | 3,810 jobs/s | 3,419 to 4,410 | 11,886 jobs/s | 9,468 to 16,339 |
| queue | done | 1,611 jobs/s | 1,379 to 1,985 | 5,690 jobs/s | 5,036 to 6,560 |

## Every measure

| Suite | System | Measure | Median | Lowest to highest |
|---|---|---|---|---|
| cache | PostgreSQL | operations | 190,739 ops/s | 188,557 to 222,320 |
| cache | Redis | operations | 189,742 ops/s | 149,678 to 275,299 |
| cache | Redis, every write synced | operations | 28,589 ops/s | 13,308 to 39,574 |
| cache | Dovy-Cache | operations | 166,702 ops/s | 158,222 to 181,363 |
| cache | Dovy-DB, over SQL | operations | 10,375 ops/s | 6,707 to 11,639 |
| cache | Dovy-DB, in the program | operations | 66,130 ops/s | 45,631 to 69,542 |
| cache | PostgreSQL | read p50 | 129 us | 111 to 131 |
| cache | Redis | read p50 | 135 us | 104 to 170 |
| cache | Redis, every write synced | read p50 | 998 us | 753 to 1,230 |
| cache | Dovy-Cache | read p50 | 100 us | 79 to 111 |
| cache | Dovy-DB, over SQL | read p50 | 2,529 us | 2,358 to 4,088 |
| cache | Dovy-DB, in the program | read p50 | 390 us | 358 to 653 |
| cache | PostgreSQL | read p99 | 657 us | 513 to 692 |
| cache | Redis | read p99 | 636 us | 263 to 1,344 |
| cache | Redis, every write synced | read p99 | 3,102 us | 1,992 to 20,759 |
| cache | Dovy-Cache | read p99 | 2,358 us | 2,198 to 2,966 |
| cache | Dovy-DB, over SQL | read p99 | 7,178 us | 5,662 to 10,658 |
| cache | Dovy-DB, in the program | read p99 | 2,041 us | 1,922 to 2,152 |
| cache | PostgreSQL | write p50 | 135 us | 114 to 136 |
| cache | Redis | write p50 | 136 us | 104 to 170 |
| cache | Redis, every write synced | write p50 | 1,087 us | 796 to 1,276 |
| cache | Dovy-Cache | write p50 | 102 us | 80 to 114 |
| cache | Dovy-DB, over SQL | write p50 | 5,459 us | 5,105 to 8,637 |
| cache | Dovy-DB, in the program | write p50 | 118 us | 109 to 208 |
| cache | PostgreSQL | write p99 | 622 us | 514 to 643 |
| cache | Redis | write p99 | 574 us | 243 to 1,251 |
| cache | Redis, every write synced | write p99 | 3,364 us | 2,031 to 20,790 |
| cache | Dovy-Cache | write p99 | 2,334 us | 2,270 to 2,816 |
| cache | Dovy-DB, over SQL | write p99 | 14,304 us | 9,400 to 17,746 |
| cache | Dovy-DB, in the program | write p99 | 1,092 us | 1,000 to 1,301 |
| counter | PostgreSQL | increments | 7,404 /s | 7,332 to 7,523 |
| counter | Redis | increments | 225,809 /s | 212,635 to 293,751 |
| counter | Redis, every write synced | increments | 67,623 /s | 4,568 to 82,914 |
| counter | Dovy-Cache | increments | 203,974 /s | 200,263 to 222,613 |
| counter | Dovy-DB, over SQL | increments | 27,912 /s | 23,054 to 37,140 |
| counter | Dovy-DB, in the program | increments | 32,821 /s | 7,636 to 37,603 |
| counter | PostgreSQL | p50 | 5,965 us | 5,800 to 6,022 |
| counter | Redis | p50 | 253 us | 200 to 270 |
| counter | Redis, every write synced | p50 | 836 us | 619 to 11,013 |
| counter | Dovy-Cache | p50 | 182 us | 168 to 191 |
| counter | Dovy-DB, over SQL | p50 | 2,022 us | 1,585 to 2,460 |
| counter | Dovy-DB, in the program | p50 | 1,873 us | 1,602 to 5,602 |
| counter | PostgreSQL | p99 | 38,992 us | 38,173 to 42,846 |
| counter | Redis | p99 | 705 us | 378 to 723 |
| counter | Redis, every write synced | p99 | 2,237 us | 1,895 to 38,467 |
| counter | Dovy-Cache | p99 | 3,233 us | 3,185 to 3,378 |
| counter | Dovy-DB, over SQL | p99 | 5,352 us | 3,023 to 5,713 |
| counter | Dovy-DB, in the program | p99 | 3,322 us | 3,053 to 24,088 |
| counter-window | Dovy-DB, over SQL | increments | 219,209 /s | 191,078 to 227,847 |
| counter-window | Dovy-DB, in the program | increments | 1,391,424 /s | 1,137,934 to 1,536,508 |
| counter-window | Dovy-DB, over SQL | p50 | 162 us | 155 to 193 |
| counter-window | Dovy-DB, in the program | p50 | 2 us | 2 to 2 |
| counter-window | Dovy-DB, over SQL | p99 | 3,296 us | 3,267 to 3,430 |
| counter-window | Dovy-DB, in the program | p99 | 412 us | 122 to 803 |
| held | PostgreSQL | claim p50 at the end | 90,176 us | 90,176 to 90,176 |
| held | Dovy-DB, over SQL | claim p50 at the end | 10,338 us | 10,338 to 10,338 |
| held | PostgreSQL | done | 36,774 jobs/s | 36,774 to 36,774 |
| held | Dovy-DB, over SQL | done | 17,676 jobs/s | 17,676 to 17,676 |
| held | PostgreSQL | size 90 s later | 102,144 KiB | 102,144 to 102,144 |
| held | Dovy-DB, over SQL | size 90 s later | 169,588 KiB | 169,588 to 169,588 |
| held | PostgreSQL | size at the end | 371,304 KiB | 371,304 to 371,304 |
| held | Dovy-DB, over SQL | size at the end | 169,588 KiB | 169,588 to 169,588 |
| latency | PostgreSQL | p50 | 806 us | 774 to 833 |
| latency | Redis | p50 | 386 us | 370 to 400 |
| latency | Redis, every write synced | p50 | 828 us | 809 to 2,683 |
| latency | Dovy-Cache | p50 | 568 us | 548 to 640 |
| latency | Dovy-DB, over SQL | p50 | 3,619 us | 1,307 to 6,149 |
| latency | Dovy-DB, in the program | p50 | 710 us | 510 to 2,221 |
| latency | PostgreSQL | p99 | 1,474 us | 1,136 to 1,568 |
| latency | Redis | p99 | 705 us | 615 to 1,504 |
| latency | Redis, every write synced | p99 | 2,340 us | 1,819 to 6,500 |
| latency | Dovy-Cache | p99 | 2,029 us | 1,518 to 5,266 |
| latency | Dovy-DB, over SQL | p99 | 15,946 us | 5,547 to 34,433 |
| latency | Dovy-DB, in the program | p99 | 3,873 us | 3,085 to 60,984 |
| million | PostgreSQL | claim p50 at the end | 10,180 us | 10,180 to 10,180 |
| million | Dovy-DB, over SQL | claim p50 at the end | 14,350 us | 14,350 to 14,350 |
| million | PostgreSQL | done | 113,676 jobs/s | 113,676 to 113,676 |
| million | Dovy-DB, over SQL | done | 10,794 jobs/s | 10,794 to 10,794 |
| million | PostgreSQL | size 90 s later | 103,576 KiB | 103,576 to 103,576 |
| million | Dovy-DB, over SQL | size 90 s later | 15,152 KiB | 15,152 to 15,152 |
| million | PostgreSQL | size at the end | 365,384 KiB | 365,384 to 365,384 |
| million | Dovy-DB, over SQL | size at the end | 15,152 KiB | 15,152 to 15,152 |
| queue | PostgreSQL | added | 62,681 jobs/s | 58,683 to 78,492 |
| queue | Redis | added | 95,283 jobs/s | 46,497 to 103,586 |
| queue | Redis, every write synced | added | 25,168 jobs/s | 18,716 to 26,012 |
| queue | Dovy-Cache | added | 11,886 jobs/s | 9,468 to 16,339 |
| queue | Dovy-DB, over SQL | added | 18,169 jobs/s | 17,611 to 20,654 |
| queue | Dovy-DB, in the program | added | 25,140 jobs/s | 21,115 to 28,085 |
| queue | PostgreSQL | done | 34,313 jobs/s | 32,622 to 34,738 |
| queue | Redis | done | 72,543 jobs/s | 42,578 to 72,910 |
| queue | Redis, every write synced | done | 21,935 jobs/s | 21,724 to 22,918 |
| queue | Dovy-Cache | done | 5,690 jobs/s | 5,036 to 6,560 |
| queue | Dovy-DB, over SQL | done | 10,664 jobs/s | 9,420 to 14,111 |
| queue | Dovy-DB, in the program | done | 12,005 jobs/s | 11,944 to 16,103 |
