# Dovy-Stream: the Raft log rewrite off the Raft loop, 2026-12-20

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel Xeon @ 2.30GHz); the brokers and Kafka's Java perf tools share the 4 cores. Two release builds of `products/broker/server` with the same runtime (that of 2026-12-19), before and after the change to `src/std/cluster/consensus/sharedlog.dovy`. `bench/stream/run.sh` (Kafka 4.4.0's `kafka-producer-perf-test.sh` and `kafka-consumer-perf-test.sh`, topics of 8 partitions, replication factor 1 on one node and 3 on three), three runs each; raw output in `bench/stream/raw/dovy-{1,3}-rewrite-{before,after}-*.txt`, summary in `2026-12-20-stream-raft-rewrite-linux-x64.json`.

## The stalls

Three-node runs had producer tails of 6 to 21 seconds now and then, in the baseline too. Runs with each node's metrics sampled every second and its log kept showed the cause. Every node keeps the Raft logs of all its groups in one file (`shared.log`). Once that file passed four times what its groups keep, the node rewrote it in its Raft loop, synchronously: about every 3 s at full load, each time pausing the loop 150 to 800 ms, growing with the file (33 to 200 MB). Closing the replaced file then freed its blocks in the loop too (46 to 255 ms). Gaps in the loop of up to 2.6 s cost elections and moved leaders. A node was counted as lost, so creating a topic with three replicas was refused while it was out.

Now the rewrite runs in a task beside the loop. It writes what each group keeps to `shared.log.rewrite`, copies the records appended meanwhile in parts of 4 MiB, and swaps once less than that is left. The swap copies the last part, syncs, renames the old file aside, renames the new one in, syncs the directory and removes the old file in a task. Opening a log finishes a swap stopped between the two renames and drops a partial rewrite (`tests/conformance/run/raft_shared_log_rewrite.dovy`). The swap now holds the loop for at most 9 ms. With the change, six consecutive runs of the 1 KiB case had no loop gap over 200 ms and no election after the first one per group.

## Results

Median of three runs by rate; worst latency of the three runs in the last columns.

| Case | 3 nodes before | 3 nodes after | worst latency before | worst latency after |
|---|---|---|---|---|
| Produce 100 B, acks=all (records/s) | 367,107 | 382,263 | 1.3 s | 1.0 s |
| Produce 1 KiB, acks=all (records/s) | 27,908 | 40,578 | 20.7 s | 2.6 s |
| Produce 100 B, acks=1 (records/s) | 266,596 | 332,889 | 3.9 s | 1.9 s |
| Consume 100 B (records/s) | 1,555,210 | 1,652,893 | | |
| Latency at 5,000 records/s, 1 KiB, acks=all | p99 199 ms | p99 204 ms | 8.0 s | 0.4 s |

Before, two of the three 1 KiB runs had a stall (11.1 s and 20.7 s) and one latency run had one (8.0 s); after, none did. The rates move with the stalls: a run without a stall was already near the after figures (the 1 KiB case's stall-free run before: 41,897 records/s).

| Case | 1 node before | 1 node after |
|---|---|---|
| Produce 100 B, acks=all (records/s) | 732,869 | 698,568 |
| Produce 1 KiB, acks=all (records/s) | 89,318 | 89,574 |
| Produce 100 B, acks=1 (records/s) | 675,219 | 667,111 |
| Consume 100 B (records/s) | 1,241,465 | 1,226,242 |

One node is within the run-to-run spread (worst latency under 0.9 s in both builds): with no followers, a paused loop held only its own clients.
