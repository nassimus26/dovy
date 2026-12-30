# Dovy-DB against PostgreSQL 17, and Dovy-DB on 1, 3 and 5 nodes, 2026-12-29

Machine: a cloud container with 4 cores of an Intel Xeon at 2.30 GHz and 16 GB, Linux x64. The server had 2 of the cores and the client the other 2, one server at a time, nothing else running. PostgreSQL 17 from its official image, tuned: `shared_buffers` 512 MB, `max_wal_size` 4 GB, `wal_buffers` 16 MB, `random_page_cost` 1.1, the rest by default. Dovy-DB has its default settings, built in release mode from the branch that this page came with. Middle of three rounds, in turn, with the lowest and highest in brackets. These runs are of 30 December, but for the `search` index and the nodes, which are of the day before. Rounds differ by up to 10%: read a smaller difference as none unless the brackets lie apart. The machine is shared, and gave both servers more on some hours than on others: compare the two columns, not this page with an older one.

Both answer a write once it is on disk, but for the row that says otherwise: there PostgreSQL uses an unlogged table, which a crash empties, and Dovy-DB `synchronous_commit = off`, which may lose the last 0.2 s.

| | Measure | Dovy-DB | PostgreSQL |
|---|---|---|---|
| Search, `gin` index | documents or rows loaded, /s | 8,320 (8,250 to 8,766) | 7,797 (7,557 to 7,869) |
| Plain rows | documents or rows loaded, /s | 87,546 (83,556 to 90,269) | 81,332 (77,678 to 88,337) |
| Cache, writes not waited for | operations, ops/s | 61,658 (60,083 to 67,888) | 69,724 (67,476 to 70,761) |
| Cache, writes not waited for | read p50, us | 448 (417 to 463) | 443 (434 to 455) |
| Cache, writes not waited for | read p99, us | 1,957 (1,732 to 2,241) | 989 (970 to 1,064) |
| Cache, writes not waited for | write p50, us | 552 (517 to 566) | 444 (437 to 452) |
| Cache, writes not waited for | write p99, us | 2,865 (2,745 to 3,123) | 1,001 (955 to 1,091) |
| Cache, each write on disk | operations, ops/s | 56,535 (56,066 to 58,321) | 63,527 (63,525 to 63,548) |
| Cache, each write on disk | read p50, us | 378 (368 to 389) | 401 (399 to 404) |
| Cache, each write on disk | read p99, us | 1,509 (1,436 to 1,515) | 846 (832 to 848) |
| Cache, each write on disk | write p50, us | 1,752 (1,681 to 1,766) | 1,442 (1,439 to 1,456) |
| Cache, each write on disk | write p99, us | 4,357 (4,321 to 4,679) | 2,614 (2,573 to 2,698) |
| Queue | added, jobs/s | 30,137 (28,718 to 30,259) | 38,895 (38,091 to 39,029) |
| Queue | done, jobs/s | 18,681 (17,921 to 18,965) | 19,546 (19,487 to 19,792) |
| From an added job to its worker | p50, us | 1,070 (1,029 to 1,073) | 674 (606 to 700) |
| From an added job to its worker | p99, us | 1,618 (1,563 to 1,681) | 1,067 (1,000 to 1,199) |
| One counter, 64 clients | increments, /s | 34,136 (33,997 to 34,810) | 4,499 (4,373 to 4,520) |
| One counter, 64 clients | p50, us | 1,843 (1,812 to 1,851) | 10,016 (8,991 to 10,337) |
| One counter, 64 clients | p99, us | 3,233 (3,158 to 3,236) | 66,623 (64,959 to 71,481) |
| Search, `search` index | documents or rows loaded, /s | 7,316 (6,998 to 7,419) | none |

Search loads are BEIR's FiQA, 57,638 posts in statements of 500 rows with the index in place; plain rows are the same posts without an index. The others are the suites of `bench/jobs`, 64 clients.

Where PostgreSQL leads:

- **Adding jobs**: 1.3 times as many a second.
- **From an added job to its worker**: 0.7 ms against 1.1 ms.
- **A cache**: 1.1 times as many operations a second, and faster slowest answers. 99 of 100 reads take at most 1.0 ms, against 2.0 ms.
- **`gin`, few matches**: a phrase takes it 0.6 ms against 1.5 ms, a count of three words 0.5 ms against 0.8 ms.
- **Updates of posts one at a time**: 2,799 a second against 789 (`gin`).
- **`vacuum` after the load**: 0.3 s against 11 s. The searches ran after it.

Where Dovy-DB leads:

- **A hot counter**: 7.6 times more.
- **Loading for search** with a `gin` index: 1.07 times as many a second.
- **`ts_rank` over many matches**: 4.9 ms against 35 ms.

Equal within the spread: jobs ended, and loading plain rows.

The figures for few matches, `ts_rank`, updates of posts and `vacuum` are of one run, earlier the same day.

## Common statements

`bench/statements/run.py`: one statement at a time from 16 connections, over 60,000 rows with an index and 20,000 rows to join. The same machine and settings, middle of three rounds.

| Statement, a second | Dovy-DB before | Dovy-DB | PostgreSQL |
|---|---|---|---|
| a row by its key | 28 | 19,052 (18,425 to 19,186) | 19,258 (19,246 to 19,574) |
| 100 rows by a span of keys | 24 | 6,956 (6,644 to 6,997) | 7,022 (7,009 to 7,183) |
| a count over 1,000 keys | 24 | 6,215 (5,802 to 6,622) | 6,881 (6,857 to 7,529) |
| a page of 20 after a key | 22 | 14,943 (13,340 to 14,968) | 15,002 (14,787 to 15,271) |
| the last 20 rows | 16 | 14,632 (13,646 to 14,830) | 14,748 (14,194 to 15,196) |
| rows by an index | 22 | 18,498 (17,141 to 19,175) | 18,745 (17,882 to 19,183) |
| a count by an index | 22 | 17,607 (16,647 to 18,475) | 19,318 (19,034 to 19,476) |
| a span of an index | 20 | 7,886 (7,648 to 8,742) | 10,713 (10,640 to 11,208) |
| a join for one row | 11 | 18,995 (18,919 to 19,222) | 17,970 (17,707 to 18,396) |
| a join by an index | 13 | 17,804 (17,553 to 17,937) | 19,038 (18,936 to 19,179) |
| an insert, `bigserial` and an index | 2,579 | 19,405 (19,216 to 19,543) | 18,476 (18,434 to 18,669) |
| an update by key | 16 | 19,627 (19,313 to 19,952) | 19,850 (18,647 to 19,891) |

The keys are reckoned in the statement (`where id = 123456 % 60000 + 1`), as many applications do with a function or a cast. Before this work Dovy-DB found a row by an index only when the condition named a plain value, and read the whole table otherwise: that is the column "before", one run. A plain value was fast already.

PostgreSQL leads on a span of an index (1.4 times), on a count by an index (1.1) and on the count over 1,000 keys (1.1), which also asks for the greatest text of the span. The other lines are level: they differ by 7% or less. For `count(*)` alone, in one run, PostgreSQL did 17,051 a second and Dovy-DB 11,250. The client is one Python process, which answers for about 20,000 statements a second: the lines near that say little about either server, but that both keep up with it.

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
