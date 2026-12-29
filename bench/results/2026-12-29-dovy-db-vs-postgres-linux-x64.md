# Dovy-DB against PostgreSQL 17, and Dovy-DB on 1, 3 and 5 nodes, 2026-12-29

Machine: a cloud container with 4 cores of an Intel Xeon at 2.30 GHz and 16 GB, Linux x64. The server had 2 of the cores and the client the other 2, one server at a time, nothing else running. PostgreSQL 17 from its official image, tuned: `shared_buffers` 512 MB, `max_wal_size` 4 GB, `wal_buffers` 16 MB, `random_page_cost` 1.1, the rest by default. Dovy-DB has its default settings, built in release mode from the branch that this page came with. Middle of three rounds, in turn, with the lowest and highest in brackets. Rounds differ by 5 to 10%: read a smaller difference as none.

Both answer a write once it is on disk, but for the row that says otherwise: there PostgreSQL uses an unlogged table, which a crash empties, and Dovy-DB `synchronous_commit = off`, which may lose the last 0.2 s.

| | Measure | Dovy-DB | PostgreSQL |
|---|---|---|---|
| Search, `gin` index | documents or rows loaded, /s | 8,038 (7,581 to 8,069) | 7,427 (7,252 to 7,469) |
| Plain rows | documents or rows loaded, /s | 51,662 (49,290 to 53,908) | 73,812 (68,905 to 80,600) |
| Cache, writes not waited for | operations, ops/s | 55,409 (53,948 to 56,520) | 56,924 (53,759 to 59,269) |
| Cache, writes not waited for | read p50, us | 496 (476 to 506) | 505 (502 to 558) |
| Cache, writes not waited for | read p99, us | 2,116 (1,999 to 2,180) | 1,458 (1,292 to 1,506) |
| Cache, writes not waited for | write p50, us | 640 (629 to 656) | 511 (505 to 555) |
| Cache, writes not waited for | write p99, us | 3,286 (3,108 to 3,321) | 1,451 (1,372 to 1,470) |
| Cache, each write on disk | operations, ops/s | 48,619 (43,012 to 50,581) | 54,030 (50,955 to 56,032) |
| Cache, each write on disk | read p50, us | 424 (410 to 475) | 444 (430 to 468) |
| Cache, each write on disk | read p99, us | 1,919 (1,914 to 2,246) | 1,110 (1,032 to 1,188) |
| Cache, each write on disk | write p50, us | 1,970 (1,892 to 2,268) | 1,694 (1,685 to 1,854) |
| Cache, each write on disk | write p99, us | 5,116 (4,686 to 6,731) | 3,691 (3,362 to 3,722) |
| Queue | added, jobs/s | 27,859 (26,516 to 28,111) | 35,040 (33,900 to 35,137) |
| Queue | done, jobs/s | 17,898 (16,993 to 18,299) | 17,044 (16,385 to 17,259) |
| From an added job to its worker | p50, us | 1,416 (1,312 to 1,417) | 935 (874 to 962) |
| From an added job to its worker | p99, us | 2,793 (2,316 to 3,210) | 2,324 (1,804 to 2,733) |
| One counter, 64 clients | increments, /s | 30,332 (30,039 to 30,976) | 3,619 (3,505 to 3,980) |
| One counter, 64 clients | p50, us | 2,046 (2,000 to 2,092) | 11,209 (10,310 to 11,694) |
| One counter, 64 clients | p99, us | 3,844 (3,824 to 3,957) | 87,532 (75,605 to 90,526) |
| Search, `search` index | documents or rows loaded, /s | 8,039 (7,709 to 8,207) | none |

Search loads are BEIR's FiQA, 57,638 posts in statements of 500 rows with the index in place; plain rows are the same posts without an index. The others are the suites of `bench/jobs`, 64 clients.

Where PostgreSQL leads:

- **Adding jobs**: a quarter more a second.
- **From an added job to its worker**: 0.9 ms against 1.4 ms.
- **Plain rows**, without an index: 1.4 times as many a second.
- **A cache with each write on disk**: about 10% more operations a second.
- **`gin`, few matches**: a phrase takes it 0.6 ms against 1.5 ms, a count of three words 0.5 ms against 0.8 ms.
- **Updates of posts one at a time**: 2,799 a second against 789 (`gin`).
- **`vacuum` after the load**: 0.3 s against 11 s. The searches ran after it.

Where Dovy-DB leads:

- **A hot counter**: 8 times more.
- **`ts_rank` over many matches**: 4.9 ms against 35 ms.
- **Loading for search**: 8% faster, just past the spread.
- **Jobs ended** and **the cache without a wait for the disk** are equal within the spread.

## Before and after

The server before this work and the one of this page, on the same machine, one run each:

| | Before | After |
|---|---|---|
| Load with the `search` index | 17.0 s | 7.5 s |
| Any word of a question, ranked: p50 / p95 | 5.2 / 11.5 ms | 3.2 / 7.1 ms |
| Updates a second, one at a time | 246 | 825 |
| On disk | 77 MB | 77 MB |
| nDCG@10 | 0.2547 | 0.2547 |

## One, three and five nodes

`bench/cluster/run.py`: one row a statement from 64 connections spread over the nodes, three copies of every row from three nodes on, each node held to half a processor, 45 s to warm up and 15 s measured, one run each.

| Nodes | Keys | Inserts a second | p50 (ms) | p99 (ms) | Processor used by each node |
|---|---|---|---|---|---|
| 1 | at random | 4,096 | 15.2 | 30.1 | 0.49 |
| 1 | growing | 4,162 | 15.1 | 29.3 | 0.49 |
| 3 | at random | 797 | 75.6 | 429.9 | 0.46, 0.43, 0.48 |
| 3 | growing | 641 | 94.7 | 290.6 | 0.47, 0.41, 0.47 |
| 5 | at random | 646 | 62.2 | 547.6 | 0.44, 0.22, 0.48, 0.36, 0.43 |
| 5 | growing | 718 | 84.1 | 274.8 | 0.45, 0.3, 0.48, 0.26, 0.25 |
| 1 | growing, `spread = 16` | 4,154 | 15.1 | 29.9 | 0.49 |
| 3 | growing, `spread = 16` | 684 | 93.7 | 320.0 | 0.47, 0.47, 0.49 |
| 5 | growing, `spread = 16` | 337 | 49.6 | 1,147.0 | 0.34, 0.16, 0.49, 0.32, 0.25 |

What this says:

- **More nodes do not make inserts faster.** A cluster keeps the data when a machine is lost; it is not a way to write more. With three copies, an insert costs all the nodes together about 14 times the processor time it takes on one: calls between nodes, three logs, three applies.
- **The order of the keys changes little.** Random and growing keys are within 25% of each other, in both directions.
- **`spread` did not help here**, and cost half the speed on five nodes: with a table on several ranges, an insert writes its row and its key in two of them, which takes a two-phase commit. It can only pay where one leader is the limit and the others have time left, which was not measured.
- **What one computer cannot show**: a real network and separate disks. All five nodes shared one disk and 4 cores.

With the same 4 cores and no limit on each node, three nodes went from 945 to about 10,000 reads by key a second, and from about 200 to about 2,000 inserts, over the work of this page.
