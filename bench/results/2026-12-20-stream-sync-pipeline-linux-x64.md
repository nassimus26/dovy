# Dovy-Stream: the Raft log sync beside the loop, 2026-12-20

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel Xeon @ 2.30GHz); the brokers and Kafka's Java perf tools share the 4 cores. Two release builds of `products/broker/server` with the same runtime, before and after the change. `bench/stream/run.sh` (Kafka 4.4.0's perf tools, topics of 8 partitions, replication factor 1 on one node and 3 on three), three runs each; raw output in `bench/stream/raw/dovy-{1,3}-pipeline-{before,after}-*.txt`, summary in `2026-12-20-stream-sync-pipeline-linux-x64.json`.

## What changed

The Raft service of a node keeps every group's log in one file and syncs it once per round of its loop. The loop waited for each sync: 1.8 ms on average, about 245 times a second per node under load, 40% of its time (`2026-12-20-stream-wakeups-linux-x64.md`). Now (`src/std/cluster/consensus/service.dovy`):

- the sync runs in a task, one at a time, and posts `Synced` to the loop's inbox when it ends; meanwhile the loop takes commands, appends and sends leaders' appends;
- a round's replies, applied entries and reads wait, in order, for a sync that started after its appends (`SyncRun.held`), so a node still acknowledges an entry only once it is on stable storage;
- a leader counts its own log for a quorum only up to the end of its log when the last finished sync started (`Raft.durableLimit`, `durableMark`, `markDurable`); a mark taken before entries were replaced is not used;
- a file the shared log's swap or a group log's snapshot replaced is closed at the next `dataSync`, never under a running sync.

The broker's seeded fault simulations (cuts, crashes, torn writes) keep every acknowledged record under the suite's seeds and 20 more (20 to 39).

## Results

Median of three runs by rate; worst latency of the three runs.

| Case | 1 node before | 1 node after | 3 nodes before | 3 nodes after |
|---|---|---|---|---|
| Produce 100 B, acks=all (records/s) | 562,430 | 652,955 | 352,858 | 307,550 |
| Produce 1 KiB, acks=all (records/s) | 84,545 | 87,063 | 38,679 | 35,557 |
| Produce 100 B, acks=1 (records/s) | 610,314 | 592,066 | 323,782 | 309,645 |
| Consume 100 B (records/s) | 1,046,572 | 1,139,601 | 1,531,394 | 1,455,604 |
| Worst latency, 1 KiB acks=all | 0.8 s | 0.9 s | 2.9 s | 1.9 s |

One node produces 100 B records 16% faster (every run after above every run before) and 1 KiB records 3% faster. Three nodes stay within this machine's run-to-run spread, which covers -13% to +13% here (the 100 B runs before: 282k to 407k; after: 299k to 397k).

## Why three nodes do not gain here

A profile of the 100 B case (perf stat, all three nodes, 5 s) finds the same processor time in both builds, 1.7 cores, and 13% more syncs after: syncs now start as soon as the last one ends, so each covers fewer appends. The three brokers and Kafka's Java load generator together keep the 4 cores busy. Three-node throughput here is bound by processor time, and the loop's wait on syncs was not on its critical path. One node, which sent no replication traffic, was waiting on its syncs and gains. On a machine with cores to spare the three-node case should behave like one node; this machine cannot show it.
