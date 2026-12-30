# Dovy-DB against PostgreSQL 17, and Dovy-DB on 1, 3 and 5 nodes, 2026-12-29

Machine: a cloud container with 4 cores of an Intel Xeon at 2.30 GHz and 16 GB, Linux x64. The server had 2 of the cores and the client the other 2, one server at a time, nothing else running. PostgreSQL 17 from its official image, tuned: `shared_buffers` 512 MB, `max_wal_size` 4 GB, `wal_buffers` 16 MB, `random_page_cost` 1.1, the rest by default. Dovy-DB has its default settings, built in release mode from the branch that this page came with. Middle of three rounds, in turn, with the lowest and highest in brackets. Rounds differ by 5 to 10%: read a smaller difference as none.

Both answer a write once it is on disk, but for the row that says otherwise: there PostgreSQL uses an unlogged table, which a crash empties, and Dovy-DB `synchronous_commit = off`, which may lose the last 0.2 s.

| | Measure | Dovy-DB | PostgreSQL |
|---|---|---|---|
| Search, `gin` index | documents or rows loaded, /s | 7,087 (6,904 to 7,480) | 7,283 (6,745 to 7,459) |
| Plain rows | documents or rows loaded, /s | 56,662 (53,354 to 58,790) | 70,761 (68,030 to 74,595) |
| Cache, writes not waited for | operations, ops/s | 51,329 (49,674 to 53,889) | 55,434 (52,600 to 59,350) |
| Cache, writes not waited for | read p50, us | 530 (508 to 556) | 542 (496 to 563) |
| Cache, writes not waited for | read p99, us | 2,465 (2,361 to 2,595) | 1,418 (1,365 to 1,542) |
| Cache, writes not waited for | write p50, us | 660 (626 to 699) | 539 (495 to 559) |
| Cache, writes not waited for | write p99, us | 3,571 (3,315 to 3,847) | 1,331 (1,328 to 1,481) |
| Cache, each write on disk | operations, ops/s | 46,352 (40,386 to 50,443) | 48,239 (46,966 to 50,811) |
| Cache, each write on disk | read p50, us | 437 (427 to 510) | 482 (475 to 510) |
| Cache, each write on disk | read p99, us | 1,989 (1,549 to 2,110) | 1,312 (1,178 to 1,366) |
| Cache, each write on disk | write p50, us | 2,103 (1,957 to 2,486) | 1,890 (1,833 to 1,971) |
| Cache, each write on disk | write p99, us | 6,268 (4,839 to 6,593) | 4,241 (3,869 to 4,766) |
| Queue | added, jobs/s | 25,267 (23,476 to 25,977) | 31,324 (30,652 to 33,495) |
| Queue | done, jobs/s | 15,201 (13,975 to 16,594) | 15,384 (15,197 to 17,792) |
| From an added job to its worker | p50, us | 1,201 (1,171 to 1,309) | 991 (937 to 1,077) |
| From an added job to its worker | p99, us | 2,525 (2,221 to 2,980) | 3,264 (1,777 to 3,371) |
| One counter, 64 clients | increments, /s | 30,037 (28,431 to 30,599) | 3,314 (3,309 to 3,353) |
| One counter, 64 clients | p50, us | 2,081 (2,056 to 2,163) | 12,480 (12,268 to 13,456) |
| One counter, 64 clients | p99, us | 3,729 (3,699 to 4,561) | 91,267 (85,171 to 93,919) |
| Search, `search` index | documents or rows loaded, /s | 7,316 (6,998 to 7,419) | none |

Search loads are BEIR's FiQA, 57,638 posts in statements of 500 rows with the index in place; plain rows are the same posts without an index. The others are the suites of `bench/jobs`, 64 clients.

Where PostgreSQL leads:

- **Plain rows**, without an index: 1.25 times as many a second.
- **Adding jobs**: 1.24 times as many a second.
- **From an added job to its worker**: 1.0 ms against 1.2 ms.
- **The slowest answers of a cache**: a read takes at most 1.4 ms in 99 of 100 cases, against 2.5 ms.
- **`gin`, few matches**: a phrase takes it 0.6 ms against 1.5 ms, a count of three words 0.5 ms against 0.8 ms.
- **Updates of posts one at a time**: 2,799 a second against 789 (`gin`).
- **`vacuum` after the load**: 0.3 s against 11 s. The searches ran after it.

Where Dovy-DB leads:

- **A hot counter**: 9 times more.
- **`ts_rank` over many matches**: 4.9 ms against 35 ms.

Equal within the spread: loading for search, jobs ended, and a cache with each write on disk. The cache without a wait for the disk is 7% slower, just past it.

The figures for few matches, `ts_rank`, updates of posts and `vacuum` are of one run, earlier the same day.

## Common statements

`bench/statements/run.py`: one statement at a time from 16 connections, over 60,000 rows with an index and 20,000 rows to join. The same machine and settings, middle of three rounds.

| Statement, a second | Dovy-DB before | Dovy-DB | PostgreSQL |
|---|---|---|---|
| a row by its key | 28 | 16,363 (15,174 to 19,039) | 17,594 (17,133 to 18,529) |
| 100 rows by a span of keys | 24 | 5,032 (4,904 to 6,442) | 6,177 (6,121 to 6,237) |
| a count over 1,000 keys | 24 | 1,846 (1,613 to 1,954) | 4,695 (4,629 to 5,662) |
| a page of 20 after a key | 22 | 6,824 (6,173 to 7,132) | 12,873 (12,722 to 14,007) |
| the last 20 rows | 16 | 11,509 (11,020 to 11,513) | 13,491 (12,262 to 13,495) |
| rows by an index | 22 | 15,655 (14,473 to 16,603) | 17,432 (17,314 to 18,221) |
| a count by an index | 22 | 15,324 (12,523 to 16,176) | 18,254 (15,176 to 18,826) |
| a span of an index | 20 | 6,090 (5,774 to 6,808) | 9,320 (8,780 to 9,617) |
| a join for one row | 11 | 15,936 (15,274 to 16,018) | 14,378 (13,859 to 15,251) |
| a join by an index | 13 | 15,029 (14,441 to 15,835) | 17,263 (17,235 to 18,219) |
| an insert, `bigserial` and an index | 2,579 | 11,163 (10,858 to 11,781) | 15,514 (13,955 to 17,786) |
| an update by key | 16 | 8,619 (8,334 to 9,023) | 16,034 (14,612 to 17,480) |

The keys are reckoned in the statement (`where id = 123456 % 60000 + 1`), as many applications do with a function or a cast. Before this work Dovy-DB found a row by an index only when the condition named a plain value, and read the whole table otherwise: that is the column "before", one run. A plain value was fast already.

PostgreSQL leads clearly on a count over many rows (2.5 times), a page (1.9), an update by key (1.9), a span of an index (1.5) and an insert (1.4). The client is one Python process, which answers for about 20,000 statements a second: the lines above 15,000 say little about either server.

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

| Nodes | Keys | Before | Inserts a second | p50 (ms) | p99 (ms) | Processor used by each node |
|---|---|---|---|---|---|---|
| 1 | at random | 4,096 | 3,928 | 15.6 | 30.1 | 0.49 |
| 1 | growing | 4,162 | 3,642 | 17.0 | 33.0 | 0.5 |
| 3 | at random | 797 | 1,588 | 38.0 | 97.3 | 0.48, 0.44, 0.49 |
| 3 | growing | 641 | 1,166 | 53.1 | 110.9 | 0.49, 0.28, 0.28 |
| 5 | at random | 646 | 1,826 | 30.4 | 120.7 | 0.47, 0.46, 0.49, 0.41, 0.27 |
| 5 | growing | 718 | 1,097 | 55.9 | 120.2 | 0.49, 0.27, 0.29, 0.09, 0.09 |
| 1 | growing, `spread = 16` | 4,154 | 3,694 | 15.7 | 40.4 | 0.49 |
| 3 | growing, `spread = 16` | 684 | 756 | 77.6 | 411.0 | 0.47, 0.43, 0.48 |
| 5 | growing, `spread = 16` | 337 | 687 | 86.0 | 335.9 | 0.42, 0.45, 0.46, 0.28, 0.27 |

"Before" is the same run on the server of earlier that day, which kept a row and its primary key apart. A table now keeps its rows under a primary key of one whole number column, so an insert writes in one range where it wrote in two.

What this says:

- **More nodes do not make inserts faster than one node.** A cluster keeps the data when a machine is lost. With three copies, an insert costs all the nodes together about 7 times the processor time it takes on one (14 before): calls between nodes, three logs, three applies.
- **Keys at random use the nodes better.** With growing keys every insert goes to the end of the table, and one leader reaches its limit while the others wait: 1,097 a second on five nodes against 1,826 with random keys. One node alone does not care.
- **`spread` did not help here**: 687 a second on five nodes against 1,097 without. Such a table keeps its rows and its keys apart, so that an insert writes in two ranges, which takes a two-phase commit. Random keys are the better way to share the work.
- **What one computer cannot show**: a real network and separate disks. All five nodes shared one disk and 4 cores.

The same three nodes on 4 cores without a limit for each, middle of three rounds, before and after:

| | Before | After |
|---|---|---|
| Inserts, keys at random, 64 connections | 3,955 | 5,008 |
| Inserts, `bigserial`, 8 connections | 758 | 1,557 |
| Inserts, `bigserial`, 64 connections | 2,820 | 2,927 |
| Rows by a key reckoned in the statement, 16 connections | 218 | 9,704 |
| 20 rows after a key, 16 connections | 154 | 2,110 |
