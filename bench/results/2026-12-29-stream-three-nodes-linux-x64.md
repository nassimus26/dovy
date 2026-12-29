# Dovy-Stream on three nodes against Apache Kafka, 29 December 2026

Machine: x86-64 Linux, 4 shared cores, 15 GB, nothing else running. Three brokers of one system at a time, with Kafka 4.4.0's own producer test on the same machine, so brokers and load share the four cores. Topics of 8 partitions with 3 replicas, `acks=all`, `linger.ms=5`, `batch.size=65536`; a first run of 500,000 records warms each cluster and is not counted. The systems took turns, in another order each round.

Median of the rounds, and the slowest and fastest of them, in records a second.

| Case | Kafka (4 rounds) | Dovy-Stream (4 rounds) | Dovy-Stream, `--no-sync` (2 rounds) |
|---|---|---|---|
| 2,000,000 records of 100 B | 325,000 (316,000 to 328,000) | 364,000 (336,000 to 378,000) | 455,000 (450,000 and 460,000) |
| 300,000 to 400,000 records of 1 KiB | 61,000 (57,000 to 67,000) | 49,000 (44,000 to 51,000) | 61,000 (59,000 and 63,000) |

Dovy-Stream writes its log to the disk before it acknowledges a record; Kafka, as it is set by default, acknowledges first and lets the system write later. `--no-sync` does the same in Dovy-Stream, so the last column is the like-for-like comparison: 1.4 times Kafka's rate for small records and the same rate for 1 KiB ones. With the log synced, Dovy-Stream is 12% faster for small records and 19% slower for 1 KiB ones.

On 20 December the same machine type gave 353,000 and 39,000 records a second for Dovy-Stream with the log synced. The changes of this week to the scheduler make no difference that can be seen here: 0.5.5, in one round between the others, made 363,000 and 50,000.

Four cores for three brokers and the load generator say little of three separate machines, where the network counts too.
