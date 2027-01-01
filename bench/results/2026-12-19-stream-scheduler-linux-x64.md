# Dovy-Stream and the runtime scheduler, 2026-12-19

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel Xeon @ 2.30GHz); the brokers and Kafka's Java perf tools share the 4 cores. The same `dovy-stream` objects (a release build of `products/broker/server`) linked with the runtime before and after the change. `bench/stream/run.sh` (Kafka 4.4.0's `kafka-producer-perf-test.sh` and `kafka-consumer-perf-test.sh`, topics of 8 partitions, replication factor 1 on one node and 3 on three), median of three runs; raw output in `bench/stream/raw/dovy-{1,3}-sched-{before,after}-*.txt`, summary in `2026-12-19-stream-scheduler-linux-x64.json`.

## What changed

A profile of a three-node cluster producing 100 B records (perf, all three nodes) showed 2.5 cores busy, of which 53% was carriers spinning with nothing to run and 24% the idle fiber walking the small-block free lists; the spinning carriers also made 780,000 `epoll_wait` calls a second. The spin came from the burst rule (spec 11.1): for 1 ms after any task starts, every idle carrier spins to the burst's end, and a broker starts tasks all the time. The walk came from `pool::spill`, which every 2 ms walks up to 256 KiB of blocks of each size class to find whether any are past that mark. Now (`src/compiler-rs/dovy_runtime/src/fiber.rs`, `pool.rs`):

- a carrier spins to a burst's end only while its burst spins end with a new task to run (time-weighted, decaying: `Worker::burst_found`, `burst_missed`); otherwise it spins as outside a burst, under the cap of half the running carriers, and tries again after some hundreds of spins;
- a spinning carrier looks at the sockets at most every 5 µs, and only one at a time;
- `spill` doubles its interval (2 ms up to 256 ms) while it finds nothing to move.

After: 1.25 cores busy in the same profile, spinning about 5%.

## Throughput and latency

| Case | 1 node before | 1 node after | 3 nodes before | 3 nodes after |
|---|---|---|---|---|
| Produce 100 B, acks=all (records/s) | 685,166 | 655,523 | 180,083 | 299,715 |
| Produce 1 KiB, acks=all (records/s) | 85,251 | 81,673 | 14,331 | 40,365 |
| Produce 100 B, acks=1 (records/s) | 708,717 | 616,143 | 178,142 | 330,251 |
| Consume 100 B (records/s) | 1,269,036 | 1,133,787 | 982,801 | 1,465,201 |
| Latency at 5,000 records/s, 1 KiB, acks=all, p50 / p99 (ms) | 1 / 51 | 1 / 30 | 54 / 452 | 2 / 190 |

Three nodes: produce 1.7x (100 B), 2.8x (1 KiB) and 1.9x (acks=1), consume 1.5x, median latency 54 ms to 2 ms. One node is within the run-to-run spread of this machine (each case's three runs overlap between before and after; the medians differ by -4% to -13%): a single node was not waiting on other nodes, so its idle carriers' spinning cost it little.

## Numeric code

The burst rule was made for numeric code that shares out each step in tasks (`bench/ai`). Its three Dovy programs, the same objects linked with both runtimes, five alternated runs each, median step time: language model 33.35 ms before, 34.83 ms after; MLP 3.31 / 3.36 ms; CNN 14.82 / 14.22 ms. The language model's runs range over 31 to 39 ms on this machine in both builds.
