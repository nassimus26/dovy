# Dovy-DB's log synced beside the engine: before and after, 2026-12-24

Until that day the fiber that runs Dovy-DB's engine also waited for each sync of its log, and every read waited with it. Now a second fiber writes and syncs the log ([the design](../../products/db/docs/log-sync.md)). What a commit and a reader may count on is the same: a commit is answered once it is on disk, and nothing that was read can be lost in a crash.

Machine: Apple M5 Pro, Linux arm64 containers in one Docker virtual machine, 4 CPUs for the server and 4 others for the client. Both builds in release mode with the same compiler (0.5.0), run in turn with `bench/jobs/run.sh`: 5 rounds of 5 s for each suite, and 2 runs of the million jobs. Other work ran on the Mac all along (load 7 to 10), and both builds were slower than in [the runs against PostgreSQL and Redis](2026-12-24-jobs-vs-postgres-redis-linux-arm64.md) that morning. So compare the two columns here with each other, not with that page.

What got better:

- **The cache over SQL**: 2.1 times the operations. The median read takes 2.3 ms instead of 5.0, and one read in a hundred takes more than 5.9 ms instead of 14.0. Writes are faster too.
- **From an added job to its worker**: the slowest 1% take less than half the time, over SQL and in the program. The medians are lower too, but their ranges overlap.

What did not:

- **The queue**: 10% to 22% fewer jobs added and ended, with ranges that overlap; an earlier series of the same day, with a first version of the change, had some of these higher and some lower. With a million jobs, 4% fewer ended, and a claim at the end takes 23 ms instead of 20. A small loss is likely here.
- **In the program**, the cache and the windowed counter are about 9% lower, within their ranges. Their writes do not wait for a sync, so they had little to gain.
- **The exact counter** is the same within its ranges.

What limits the cache over SQL now is not the log. On the Mac itself, without containers, the same suite did 12,523 operations a second, and 12,945 with its writes taken out (one run each, first version of the change). The rest is what the SQL server spends on each statement, which [came down the next day](2026-12-25-statement-cost-before-after-linux-arm64.md).

| Suite | Dovy-DB | Measure | Before | Lowest to highest | After | Lowest to highest |
|---|---|---|---|---|---|---|
| cache | over SQL | operations | 5,558 ops/s | 4,826 to 6,386 | 11,654 ops/s | 7,215 to 15,067 |
| cache | over SQL | read p50 | 5,008 us | 4,456 to 5,856 | 2,293 us | 1,606 to 3,859 |
| cache | over SQL | read p99 | 13,957 us | 11,693 to 16,092 | 5,885 us | 5,726 to 8,581 |
| cache | over SQL | write p50 | 7,501 us | 6,820 to 9,082 | 5,563 us | 4,674 to 7,449 |
| cache | over SQL | write p99 | 17,203 us | 15,344 to 24,186 | 11,429 us | 10,461 to 14,898 |
| cache | in the program | operations | 53,797 ops/s | 41,990 to 63,735 | 49,071 ops/s | 35,137 to 61,997 |
| cache | in the program | read p50 | 539 us | 398 to 714 | 581 us | 406 to 883 |
| cache | in the program | read p99 | 2,168 us | 1,987 to 2,419 | 2,375 us | 2,243 to 2,631 |
| cache | in the program | write p50 | 168 us | 122 to 225 | 185 us | 122 to 288 |
| cache | in the program | write p99 | 1,103 us | 973 to 1,335 | 1,236 us | 1,198 to 1,624 |
| counter | over SQL | increments | 18,892 /s | 14,851 to 21,903 | 21,904 /s | 14,366 to 24,750 |
| counter | over SQL | p50 | 2,955 us | 2,565 to 3,420 | 2,564 us | 2,274 to 4,012 |
| counter | over SQL | p99 | 6,435 us | 5,769 to 49,250 | 5,974 us | 5,542 to 8,658 |
| counter | in the program | increments | 22,781 /s | 11,407 to 28,791 | 22,694 /s | 18,261 to 35,534 |
| counter | in the program | p50 | 2,404 us | 1,949 to 2,474 | 2,607 us | 1,585 to 3,217 |
| counter | in the program | p99 | 6,104 us | 5,659 to 128,428 | 5,971 us | 4,416 to 7,626 |
| counter-window | over SQL | increments | 150,056 /s | 125,292 to 163,552 | 144,985 /s | 113,686 to 169,658 |
| counter-window | over SQL | p50 | 289 us | 258 to 337 | 289 us | 241 to 373 |
| counter-window | over SQL | p99 | 3,222 us | 3,107 to 3,600 | 3,530 us | 3,021 to 3,705 |
| counter-window | in the program | increments | 1,431,629 /s | 1,266,457 to 1,620,188 | 1,304,864 /s | 1,215,126 to 1,642,884 |
| counter-window | in the program | p50 | 1 us | 1 to 2 | 2 us | 1 to 2 |
| counter-window | in the program | p99 | 1,006 us | 717 to 1,148 | 960 us | 899 to 1,331 |
| latency | over SQL | p50 | 5,397 us | 1,736 to 6,953 | 3,484 us | 2,116 to 3,632 |
| latency | over SQL | p99 | 20,939 us | 10,688 to 32,377 | 9,601 us | 8,402 to 22,927 |
| latency | in the program | p50 | 2,586 us | 727 to 7,990 | 1,436 us | 556 to 1,709 |
| latency | in the program | p99 | 23,706 us | 10,053 to 192,098 | 7,789 us | 4,227 to 23,181 |
| queue | over SQL | added | 12,367 jobs/s | 10,125 to 13,640 | 9,782 jobs/s | 7,374 to 21,158 |
| queue | over SQL | done | 9,807 jobs/s | 6,364 to 11,236 | 8,801 jobs/s | 6,710 to 11,921 |
| queue | in the program | added | 14,003 jobs/s | 12,399 to 23,589 | 10,989 jobs/s | 9,350 to 14,473 |
| queue | in the program | done | 9,610 jobs/s | 7,979 to 13,400 | 8,381 jobs/s | 8,169 to 8,669 |
| held | over SQL | claim p50 at the end | 15,752 us | 11,054 to 20,451 | 18,379 us | 18,150 to 18,608 |
| held | over SQL | done | 8,236 jobs/s | 6,959 to 9,514 | 7,945 jobs/s | 5,974 to 9,916 |
| held | over SQL | size 90 s later | 47,832 KiB | 46,944 to 48,720 | 31,356 KiB | 23,824 to 38,888 |
| held | over SQL | size at the end | 47,832 KiB | 46,944 to 48,720 | 31,356 KiB | 23,824 to 38,888 |
| million | over SQL | claim p50 at the end | 19,503 us | 19,279 to 19,727 | 23,268 us | 22,774 to 23,762 |
| million | over SQL | done | 7,911 jobs/s | 7,611 to 8,211 | 7,568 jobs/s | 7,417 to 7,720 |
| million | over SQL | size 90 s later | 30,256 KiB | 13,656 to 46,856 | 48,124 KiB | 46,360 to 49,888 |
| million | over SQL | size at the end | 30,256 KiB | 13,656 to 46,856 | 48,124 KiB | 46,360 to 49,888 |

The sizes of the queue depend on when the last merge ran.
