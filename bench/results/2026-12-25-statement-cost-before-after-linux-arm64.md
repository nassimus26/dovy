# Dovy-DB's cost per statement: before and after, 2026-12-25

A session of Dovy-DB's SQL server asks the engine's fiber for what a statement needs, and each question is a round trip between two fibers. On the cache suite, a statement made about 12 of them: 10 were reads, many of the catalog. The engine's fiber was busy about 88% of the time, in one instrumented run. Now a `select` by key makes one round trip ([the design](../../products/db/docs/statement-cost.md)).

Machine: Apple M5 Pro, Linux arm64 containers in one Docker virtual machine, 4 CPUs for the server and 4 others for the client. Both builds in release mode with the same compiler, run in turn with `bench/jobs/run.sh dovydb`: 5 rounds of 5 s for each suite, and the order swapped at each round. Both use the same client program. Other work ran on the Mac all along (load 6 to 14). So compare the two columns here with each other, not with the pages of other days.

- **The cache over SQL**: 2.2 times the operations, and the ranges do not overlap. The median read takes 0.39 ms instead of 1.84. Writes, one operation in ten, still wait for the disk (4.0 ms at the median), and take the clients about as much time as the nine reads.
- **The queue, the exact counter and the latency of a job**: no clear change. Their ranges overlap widely. Their steps were one round trip each already.

With the writes taken out, on the Mac itself, the cache suite went from 9,643 to 52,459 reads a second (one run each, on a first version of the change).

| Suite | Measure | Before | Lowest to highest | After | Lowest to highest |
|---|---|---|---|---|---|
| cache | operations | 14,086 ops/s | 5,331 to 15,498 | 31,042 ops/s | 30,052 to 36,051 |
| cache | read p50 | 1,843 us | 1,195 to 3,807 | 392 us | 223 to 561 |
| cache | read p99 | 5,790 us | 4,381 to 26,518 | 2,348 us | 1,764 to 2,655 |
| cache | write p50 | 5,044 us | 4,255 to 12,356 | 4,015 us | 3,242 to 4,383 |
| cache | write p99 | 52,042 us | 12,370 to 422,280 | 10,711 us | 8,769 to 21,560 |
| queue | added | 8,059 jobs/s | 7,176 to 17,410 | 12,915 jobs/s | 8,781 to 12,996 |
| queue | done | 7,694 jobs/s | 6,604 to 12,129 | 8,120 jobs/s | 4,870 to 14,566 |
| counter | increments | 17,781 /s | 14,470 to 23,730 | 22,844 /s | 3,368 to 26,985 |
| counter | p50 | 2,925 us | 2,177 to 3,293 | 2,438 us | 1,914 to 16,283 |
| counter | p99 | 8,274 us | 6,583 to 16,528 | 8,508 us | 5,323 to 69,801 |
| latency | p50 | 3,668 us | 1,872 to 4,546 | 3,950 us | 1,230 to 4,464 |
| latency | p99 | 10,702 us | 9,370 to 36,908 | 12,510 us | 3,930 to 24,310 |

One of the five counter runs after the change gave 3,368 increments a second, far below the others, and one cache run before it gave 5,331: other work on the machine is the likely cause, but we did not check. The medians leave them out, and the ranges show them.

Dovy-DB inside a program and the million jobs were not measured this time.
