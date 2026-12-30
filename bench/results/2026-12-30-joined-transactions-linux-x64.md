# Transactions over several products

30 December 2026, Linux x64, release builds. Reproduce with `db/stress/join_bench.py`.

Every program ran on one machine with 4 processor cores: the clients, Dovy-DB, PostgreSQL 16, MySQL 8, Dovy-Stream and the adapters. Its disk confirms a sync much faster than most. So the figures compare the cases with each other; they are not what separate servers reach. Each transaction writes one row, or sends one message, in each product. Each case ran twice for 8 seconds; the better run is shown, and the other one was within 21% of it.

| Transaction over | 1 client, a second | 8 clients | 64 clients | Middle wait, 8 clients | Slowest 1%, 8 clients |
|---|---|---|---|---|---|
| PostgreSQL alone | 7,384 | 25,360 | 18,142 | 0.29 ms | 0.68 ms |
| PostgreSQL alone, prepared then committed | 2,641 | 9,730 | 7,520 | 0.77 ms | 1.71 ms |
| Dovy-DB alone | 2,232 | 8,474 | 10,713 | 0.90 ms | 1.65 ms |
| Dovy-DB + Dovy-Stream | 492 | 1,425 | 1,871 | 5.33 ms | 9.04 ms |
| Dovy-DB + PostgreSQL | 396 | 1,577 | 2,095 | 4.82 ms | 8.02 ms |
| Dovy-DB + MySQL | 350 | 1,213 | 1,669 | 6.16 ms | 17.18 ms |
| Dovy-DB + all three | 217 | 646 | 799 | 11.54 ms | 37.93 ms |

**How long PostgreSQL's rows stay locked** between `ready` and the commit, in the middle:

| | 1 client | 8 clients | 64 clients |
|---|---|---|---|
| PostgreSQL alone, prepared then committed | 0.18 ms | 0.38 ms | 0.90 ms |
| Dovy-DB + PostgreSQL | 0.92 ms | 1.77 ms | 8.78 ms |
| Dovy-DB + all three | 1.04 ms | 2.23 ms | 13.47 ms |

- A transaction over two products costs more than two transactions apart: each product writes its part to disk twice, and is asked and told over HTTP with signed calls.
- With 64 clients the processor is the limit: all programs share the 4 cores.
