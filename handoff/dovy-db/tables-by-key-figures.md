# Figures: Dovy-DB (0.6.0 sum + lead06) against PostgreSQL 17, 30 Dec 2026

A second, middle of 3 rounds of 3 s each. pgbench, 16 connections. Server held to 2 cores of a
shared 4-core Linux machine, client on the other 2. The machine is shared: single rounds differ
by up to 40%, so a difference under about 10% says nothing.

The measured build is lead06 (729697710) PLUS the runtime bundle
(runtime/runtime-on-1c41e5aba.bundle) PLUS answer-together.patch. lead06 alone is slower.

| Statement | Simple: Dovy-DB | PostgreSQL | ratio | Prepared: Dovy-DB | PostgreSQL | ratio |
|---|---|---|---|---|---|---|
| row by key | 87,040 | 32,725 | 2.66 | 81,789 | 60,067 | 1.36 |
| 100 rows by key | 22,971 | 20,326 | 1.13 | 22,814 | 21,121 | 1.08 |
| sum of 1,000 rows | 7,284 | 4,573 | 1.59 | 7,342 | 5,030 | 1.46 |
| page | 58,491 | 26,061 | 2.24 | 48,345 | 44,375 | 1.09 |
| last 20 rows | 49,131 | 30,356 | 1.62 | 45,867 | 48,983 | **0.94** |
| by index | 63,725 | 31,424 | 2.03 | 61,938 | 53,782 | 1.15 |
| count by index | 92,930 | 31,326 | 2.97 | 90,522 | 52,957 | 1.71 |
| span of an index | 19,465 | 14,361 | 1.36 | 19,896 | 14,133 | 1.41 |
| join of one row | 70,232 | 13,262 | 5.30 | 63,868 | 46,561 | 1.37 |
| join by index | 70,516 | 21,442 | 3.29 | 65,000 | 44,269 | 1.47 |
| insert of one row | 14,311 | 21,090 | **0.68** | 13,421 | 21,620 | **0.62** |
| update of one row | 16,206 | 14,226 | 1.14 | 15,385 | 21,414 | **0.72** |
| update of one busy row | 16,242 | 3,268 | 4.97 | 16,041 | 3,911 | 4.10 |

Load: client 6 to 44% (never the limit). Servers 80 to 100% on reads; on writes Dovy-DB 59 to 66%,
PostgreSQL 74 to 86%: Dovy-DB waits there.

## Why one-row writes are behind

Under strace (which slows both) an fdatasync took about 180 to 230 us in Dovy-DB and 35 to 40 us in
PostgreSQL. A small program on the same disk shows:
- the zeros written 256 KB ahead work: about 50 us, as with a file written whole before;
- `statx` before the write costs nothing; `fstat` doubles the sync (about 50 to 90-107 us);
- a pause of 200 us between two syncs makes the next one 105 to 150 us, also when the core spins.

So the layout of the log is not the cause. The pauses are the likely one (thread wake-ups between
sync and next write); not proved, since no server without the wake-ups has been measured.

## Not measured on this sum
Many-row upserts, plain loading, queue, counters, ranked search, disk size, Windows, macOS.
