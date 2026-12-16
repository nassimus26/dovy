# Status

Dovy-Stream, step 5.3 of the [roadmap](../../spec/roadmap.md), is about 95% built (checked on 2026-12-16). Its broker runs as one node or as a cluster: Kafka's clients and tools connect to it unchanged, its partitions are stored in Dovy-DB and replicated by Raft, a lost leader is replaced without losing an acknowledged record, replicas move by themselves when a node joins or is lost, transactions give exactly once, compacted topics keep the newest record of each key, every API is served in Kafka's flexible versions, with fetch sessions, and tiered storage keeps older records in a directory or an S3 bucket while the nodes keep only the recent ones. Simulated fault runs replayable from a seed check that no acknowledged record is lost through cuts, crashes and a new node, and Kafka clients' own test suites (librdkafka's and franz-go's) run against three nodes, one of them killed partway; the first benchmark against Kafka is published, with every case Dovy loses (below).

## Works today

| Feature | Where | Tested by |
|---|---|---|
| The broker on one node: Kafka's wire protocol (27 APIs, [Compatibility](compatibility.md)), in their flexible versions too, with codecs generated from Kafka 4.4's schemas (`messages.dovy`), incremental fetch sessions (`fetch.dovy`), the admin APIs of `kafka-transactions.sh` and `kafka-cluster.sh` (`admin.dovy`), one fiber per connection, fetches that wait for the next produce | `stream/broker/src/server.dovy`, `wire.dovy`, `messages.dovy`, `fetch.dovy`, `admin.dovy` | `stream/broker/src/server_test.dovy`, `admin_test.dovy`; `stream/tests/sessions.py`; Kafka 4.4's tools |
| Partitions as logs on Dovy-DB: each record batch one key of the database, written through its write-ahead log and synced before the produce is acknowledged; an index of the batches loaded at start | `stream/broker/src/log.dovy`, `batch.dovy`, `topics.dovy` | the same, including a restart that keeps the log and the offsets |
| Record batches kept as producers wrote them (any compression), checked by their CRC-32C, given their offsets without being decoded | `stream/broker/src/batch.dovy` | lz4 batches from confluent-kafka, `stream/tests/clients.py` |
| Idempotent producers: producer ids that survive a restart, retried batches recognised among the last five and not stored twice, sequence gaps refused | `stream/broker/src/log.dovy`, `offsets.dovy` | librdkafka and confluent-kafka with idempotence on |
| Consumer groups: the classic protocol (join, sync, heartbeat, leave), rebalancing when members come and go or miss their session, committed offsets kept in Dovy-DB | `stream/broker/src/groups.dovy`, `offsets.dovy` | two consumers sharing four partitions, then one taking all; Kafka's `kafka-consumer-groups.sh` |
| Topics: created by the admin API or on first use, deleted with their data; retention by time and size; `DeleteRecords` | `stream/broker/src/topics.dovy`, `server.dovy` | `server_test.dovy`, kafka-python's admin client, `kafka-topics.sh` |
| Clusters: each partition a Raft group on its replicas, the metadata (topics, offsets, producer ids, brokers) a Raft group on every node, the group coordinator on the metadata leader, leaders announced to the nodes that keep no replica | `stream/broker/src/cluster.dovy` | `stream/broker/src/cluster_test.dovy`: three brokers in one process serving a group, a partition's leader lost while producers and consumers go on, partitions with one replica found through any broker; three `dovy-stream` processes with one killed (`kill -9`) under load and restarted |
| Replicas moved when a node joins (it becomes a metadata voter and takes replicas from the busiest nodes, replaying their logs) or is lost past a grace (its replicas go to the live nodes keeping fewest); `--join` and `--reassign-after` | `stream/broker/src/cluster.dovy` | `cluster_test.dovy`: a fourth node joining, a node lost for good; four `dovy-stream` processes, one killed under load, its replicas moved and all records read, then restarted and given replicas again |
| Transactions and exactly once: the broker as transaction coordinator (state in Dovy-DB, replicated through the metadata group), producers fenced by epoch, commit and abort markers, `read_committed` reads up to the last stable offset with aborted transactions listed, timeouts | `stream/broker/src/txn.dovy`, `log.dovy` | `txn_test.dovy`, `cluster_test.dovy`; `stream/tests/transactions.py` (confluent-kafka copier, exactly once with the coordinator killed); Kafka's transactional perf producer |
| Log compaction: the newest record of each key kept, offsets unchanged, tombstones dropped after `delete.retention.ms`, batches of every codec read (gzip, Snappy, LZ4, zstd) | `stream/broker/src/compact.dovy`, `codecs.dovy` | `compact_test.dovy` |
| Tiered storage: closed runs of batches copied to a directory or an S3 bucket by the partition's leader and recorded through Raft, local copies dropped past `local.retention.ms`, old records read back from the store, retention deleting segments; partitions' Raft logs replaced by snapshots, so a new replica copies only the recent batches | `stream/broker/src/tier.dovy`, `snapshot.dovy` | `tier_test.dovy`, `cluster_test.dovy`; three `dovy-stream` processes with Kafka's tools, a node killed and one joining |
| Simulated fault runs replayable from a seed: three brokers on a simulated network and disks under a virtual clock, a node cut off, crashed with torn writes and replaced while producers write, every acknowledged record checked; moves left halfway finished later, voters kept in line with the metadata | `stream/broker/src/sim_test.dovy`, `cluster.dovy` | `sim_test.dovy`, six seeds, and 36 more runs in a sweep |
| Kafka clients' own test suites: librdkafka 2.16's (one node and three, a node killed partway and a fourth joining) and franz-go's (three nodes); they found and drove the fixes listed in [Clusters](clusters.md): consumer groups stored through the metadata so a new coordinator carries on, leaders kept under load (logs synced side by side, a Raft loop that never waits for its appliers), new leaders that serve only once caught up, a node-wide memory budget for Raft logs, an exactly-once bug in transaction markers, placement on live nodes only | `stream/broker/src/groups.dovy`, `txn.dovy`, `log.dovy`, `cluster.dovy`; `std/cluster/consensus/service.dovy` | the suites, see [Compatibility](compatibility.md) |
| The `dovy-stream` command, alone or as a cluster node | `stream/server` | `stream/tests/clients.py` against one node and against three |
| The Kafka client for Dovy programs: producers with idempotence and transactions, consumers in groups with committed offsets, topic administration, librdkafka's mock cluster | `packages/kafka` | `packages/kafka/src/lib_test.dovy`, and the broker's own tests |
| What the cluster will run on: SWIM membership, Raft with thousands of groups per node (`cluster.consensus`, `RaftHost`), replicated state machines, `cluster.rebalancing`, deterministic simulation, the `objectstore` package | `std/cluster`, `std/objectstore` | Dovy-DB's cluster tests and the conformance suite |

## Planned, in order

| Item | Weight | Done |
|---|---|---|
| The broker: topics as partitioned logs on Dovy-DB's write-ahead log, replicated by Raft, reassigned when a node joins or is lost; Kafka's wire protocol (produce, fetch, metadata, admin, consumer groups with rebalancing and committed offsets); retention by time and size; log compaction | 45% | 100%: the protocol (27 APIs in their flexible versions, fetch sessions, the transaction admin APIs), groups, offsets, retention and log compaction, on one node and replicated by Raft with failover, replicas moved when a node joins or is lost |
| Guarantees: idempotent and transactional producers, exactly-once reads with transactions, tiered storage to object storage, and the `kafka` package tested against the broker | 35% | 100%: idempotent and transactional producers, exactly once with `read_committed`, tiered storage to a directory or an S3 bucket with Raft snapshots for new replicas, and the `kafka` package tested against the broker |
| Simulated fault runs replayable from a seed; Kafka clients' test suites run against it; benchmarks against Kafka published with the cases Dovy loses; this documentation completed | 20% | 75%: simulated fault runs replayable from a seed; librdkafka's and franz-go's test suites against three nodes, franz-go's at its full default load, librdkafka's with a node lost and one joining; the first benchmark against Kafka, below. Left: producer throughput, and this documentation completed |

## Benchmark against Kafka

The first benchmark, on 2026-12-16, ran Apache Kafka 4.4.0 (the latest release, KRaft mode, OpenJDK 21.0.13, a 1 GiB heap per node, default settings) and `dovy-stream` built by dovy 0.1.1 one after the other on one 4-core x86-64 cloud machine, measured by Kafka's own `kafka-producer-perf-test` and `kafka-consumer-perf-test`, on topics of 8 partitions (median of three runs; three replicas on three nodes). Dovy loses every case today:

| Case | One node: Dovy / Kafka | Three nodes: Dovy / Kafka |
|---|---|---|
| Produce 100 B records, `acks=all` | 150k / 844k records/s (18%) | 63k / 524k (12%) |
| Produce 1 KiB records, `acks=all` | 11k / 197k (6%) | 4.6k / 101k (5%) |
| Produce 100 B records, `acks=1` | 72k / 917k (8%) | 29k / 547k (5%) |
| Consume 100 B records | 848k / 1.54M (55%) | 1.20M / 1.24M (97%) |
| 99th percentile latency at 5,000 records/s | 586 ms / 10 ms | 2,063 ms / 20 ms |

Dovy also slows as its store grows: its second and third runs are up to three times slower than the first, where Kafka's get faster as the JVM warms up. Dovy syncs every produce to disk before answering and Kafka by default does not, but running Dovy with `--no-sync` gives the same figures, so the disk is not what holds it back; finding what does is the next step. The chart is on the [ecosystem page](https://dovy.cc/ecosystem.html#stream); the raw output, the scripts and the summary are in `bench/stream` and `bench/results/2026-12-16-stream-vs-kafka-linux-x64.json`.

## Done when

Existing Kafka clients run their own test suites against a three-node cluster that loses a node and keeps serving, and gains a node and rebalances onto it without stopping; simulated fault runs pass; the benchmarks against Kafka are published.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Stream's documentation.
