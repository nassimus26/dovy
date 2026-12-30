# Dovy-DB against PostgreSQL 17, and Dovy-DB on 1, 3 and 5 nodes, 2026-12-29

Machine: a cloud container with 4 cores of an Intel Xeon at 2.30 GHz and 16 GB, Linux x64. The server had 2 of the cores and the client the other 2, one server at a time, nothing else running. PostgreSQL 17 from its official image, tuned: `shared_buffers` 512 MB, `max_wal_size` 4 GB, `wal_buffers` 16 MB, `random_page_cost` 1.1, the rest by default. Dovy-DB has its default settings, built in release mode from the branch that this page came with. Middle of three rounds, in turn, with the lowest and highest in brackets. These runs are of 30 December, but for the `search` index and the nodes, which are of the day before. Rounds differ by 5 to 10%: read a smaller difference as none.

Both answer a write once it is on disk, but for the row that says otherwise: there PostgreSQL uses an unlogged table, which a crash empties, and Dovy-DB `synchronous_commit = off`, which may lose the last 0.2 s.

| | Measure | Dovy-DB | PostgreSQL |
|---|---|---|---|
| Search, `gin` index | documents or rows loaded, /s | 7,823 (7,586 to 7,842) | 7,439 (7,044 to 7,536) |
| Plain rows | documents or rows loaded, /s | 56,020 (54,510 to 60,906) | 82,953 (79,439 to 83,217) |
| Cache, writes not waited for | operations, ops/s | 59,808 (55,223 to 59,975) | 52,935 (51,417 to 59,734) |
| Cache, writes not waited for | read p50, us | 460 (458 to 498) | 574 (504 to 576) |
| Cache, writes not waited for | read p99, us | 2,119 (1,975 to 2,135) | 1,387 (1,259 to 1,560) |
| Cache, writes not waited for | write p50, us | 577 (571 to 635) | 572 (505 to 580) |
| Cache, writes not waited for | write p99, us | 3,280 (3,133 to 3,314) | 1,476 (1,378 to 1,635) |
| Cache, each write on disk | operations, ops/s | 51,865 (49,070 to 53,938) | 51,600 (45,157 to 54,068) |
| Cache, each write on disk | read p50, us | 406 (392 to 428) | 462 (452 to 476) |
| Cache, each write on disk | read p99, us | 1,609 (1,577 to 1,702) | 1,252 (1,072 to 1,769) |
| Cache, each write on disk | write p50, us | 1,929 (1,842 to 1,968) | 1,802 (1,729 to 1,820) |
| Cache, each write on disk | write p99, us | 5,270 (4,933 to 5,427) | 3,813 (3,429 to 5,436) |
| Queue | added, jobs/s | 27,486 (27,025 to 29,164) | 34,351 (31,332 to 35,242) |
| Queue | done, jobs/s | 16,325 (15,899 to 16,416) | 16,553 (15,768 to 17,553) |
| From an added job to its worker | p50, us | 1,176 (1,139 to 1,187) | 973 (948 to 1,051) |
| From an added job to its worker | p99, us | 2,480 (2,052 to 2,492) | 2,519 (1,824 to 2,566) |
| One counter, 64 clients | increments, /s | 31,038 (30,494 to 31,100) | 3,430 (3,321 to 3,799) |
| One counter, 64 clients | p50, us | 2,011 (2,010 to 2,051) | 12,320 (11,159 to 13,744) |
| One counter, 64 clients | p99, us | 3,707 (3,677 to 3,752) | 83,161 (74,317 to 89,496) |
| Search, `search` index | documents or rows loaded, /s | 7,316 (6,998 to 7,419) | none |

Search loads are BEIR's FiQA, 57,638 posts in statements of 500 rows with the index in place; plain rows are the same posts without an index. The others are the suites of `bench/jobs`, 64 clients.

Where PostgreSQL leads:

- **Plain rows**, without an index: 1.5 times as many a second.
- **Adding jobs**: 1.25 times as many a second.
- **From an added job to its worker**: 1.0 ms against 1.2 ms.
- **The slowest answers of a cache**: a read takes at most 1.4 ms in 99 of 100 cases, against 2.1 ms.
- **`gin`, few matches**: a phrase takes it 0.6 ms against 1.5 ms, a count of three words 0.5 ms against 0.8 ms.
- **Updates of posts one at a time**: 2,799 a second against 789 (`gin`).
- **`vacuum` after the load**: 0.3 s against 11 s. The searches ran after it.

Where Dovy-DB leads:

- **A hot counter**: 9 times more.
- **`ts_rank` over many matches**: 4.9 ms against 35 ms.

Equal within the spread: loading for search, jobs ended, and the cache, with and without a wait for the disk.

The figures for few matches, `ts_rank`, updates of posts and `vacuum` are of one run, earlier the same day.

## Common statements

`bench/statements/run.py`: one statement at a time from 16 connections, over 60,000 rows with an index and 20,000 rows to join. The same machine and settings, middle of three rounds.

| Statement, a second | Dovy-DB before | Dovy-DB | PostgreSQL |
|---|---|---|---|
| a row by its key | 28 | 17,665 (16,691 to 18,564) | 18,712 (17,632 to 19,010) |
| 100 rows by a span of keys | 24 | 6,314 (6,305 to 6,541) | 6,068 (5,976 to 6,272) |
| a count over 1,000 keys | 24 | 5,660 (5,205 to 6,121) | 4,650 (4,446 to 5,696) |
| a page of 20 after a key | 22 | 12,872 (12,714 to 14,112) | 13,229 (12,678 to 13,696) |
| the last 20 rows | 16 | 13,542 (12,475 to 13,915) | 13,278 (12,673 to 13,680) |
| rows by an index | 22 | 16,175 (13,895 to 17,205) | 17,967 (17,077 to 18,071) |
| a count by an index | 22 | 16,057 (15,739 to 17,060) | 18,839 (17,682 to 19,125) |
| a span of an index | 20 | 7,277 (7,162 to 7,644) | 9,657 (9,315 to 10,405) |
| a join for one row | 11 | 16,857 (16,316 to 16,976) | 15,695 (13,940 to 16,655) |
| a join by an index | 13 | 15,808 (15,422 to 15,982) | 17,635 (16,578 to 18,085) |
| an insert, `bigserial` and an index | 2,579 | 11,214 (11,205 to 13,108) | 16,924 (16,175 to 17,586) |
| an update by key | 16 | 17,419 (17,400 to 17,817) | 18,004 (17,629 to 18,707) |

The keys are reckoned in the statement (`where id = 123456 % 60000 + 1`), as many applications do with a function or a cast. Before this work Dovy-DB found a row by an index only when the condition named a plain value, and read the whole table otherwise: that is the column "before", one run. A plain value was fast already.

PostgreSQL leads clearly on an insert (1.5 times) and a span of an index (1.3). Dovy-DB leads on the count over 1,000 keys, which also asks for the greatest text of the span: PostgreSQL compares texts by the rules of a language, its default here, and Dovy-DB by their bytes. For `count(*)` alone, in one run, PostgreSQL did 17,051 a second and Dovy-DB 11,250. The client is one Python process, which answers for about 20,000 statements a second: the lines above 15,000 say little about either server.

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
