# Transactions over several products

30 December 2026, Linux x64, release builds. Reproduce with `db/stress/join_bench.py`.

Every program ran on one machine with 4 processor cores: the clients, Dovy-DB, PostgreSQL 16, MySQL 8, Dovy-Stream and the adapters. Its disk confirms a sync much faster than most. So the figures compare the cases with each other; they are not what separate servers reach. Each transaction writes one row, or sends one message, in each product. Each case ran twice for 8 seconds; the better run is shown, and the other one was within 25% of it.

| Transaction over | 1 client, a second | 8 clients | 64 clients | Middle wait, 8 clients | Slowest 1%, 8 clients |
|---|---|---|---|---|---|
| PostgreSQL alone | 8,093 | 25,245 | 17,366 | 0.29 ms | 0.70 ms |
| PostgreSQL alone, prepared then committed | 2,612 | 8,779 | 7,146 | 0.86 ms | 1.88 ms |
| Dovy-DB alone | 2,115 | 7,826 | 11,187 | 0.95 ms | 2.07 ms |
| Dovy-DB + Dovy-Stream | 327 | 1,452 | 2,308 | 5.27 ms | 8.97 ms |
| Dovy-DB + PostgreSQL | 395 | 1,487 | 2,494 | 5.11 ms | 8.78 ms |
| Dovy-DB + MySQL | 340 | 1,155 | 1,975 | 6.52 ms | 11.34 ms |
| Dovy-DB + all three | 219 | 663 | 976 | 11.59 ms | 17.52 ms |

**How long PostgreSQL's rows stay locked** between `ready` and the commit, in the middle:

| | 1 client | 8 clients | 64 clients |
|---|---|---|---|
| PostgreSQL alone, prepared then committed | 0.18 ms | 0.42 ms | 0.91 ms |
| Dovy-DB + PostgreSQL | 0.95 ms | 2.01 ms | 8.96 ms |
| Dovy-DB + all three | 1.03 ms | 2.26 ms | 15.88 ms |

- A transaction over two products costs more than two transactions apart: each product writes its part to disk twice, and is asked and told over HTTP with signed calls.
- With 64 clients the processor is the limit: all programs share the 4 cores.
- With many clients, the calls of several transactions travel together. So 64 clients get more done than 8.
