# Overview

Dovy-Stream is an event-streaming broker written in Dovy. Kafka producers and consumers, in any language, connect to it unchanged. Its topics are partitioned logs kept on Dovy-DB's write-ahead log, replicated by Raft, moved automatically when nodes come and go, and tiered to object storage when they grow old.

> **Status.** The broker is planned (step 5.3 of the [roadmap](../../spec/roadmap.md), 0% today), after the compiler written in Dovy. The Kafka client for Dovy programs, the `kafka` package, works today and is tested against librdkafka's mock cluster. See [Status](status.md).

## Two parts

| Part | What it is | Status |
|---|---|---|
| **The `kafka` package** | A Kafka client for Dovy programs over librdkafka: producers with idempotence and transactions, consumers in groups with committed offsets, topic administration, an in-process mock cluster for tests | Works today |
| **The broker** | A cluster of nodes that answer Kafka's wire protocol: produce, fetch, metadata, admin, consumer groups, transactions | Planned |

## Why a broker written in Dovy

- **Kafka's protocol, unchanged.** Producers, consumers, Kafka Connect, Kafka Streams and the command-line tools connect as they are. Kafka clients' own test suites run against it.
- **One binary, consensus built in.** Each partition is a Raft group on Dovy's cluster runtime. There is no ZooKeeper, no separate controller quorum, and nothing else to run.
- **Rebalancing without an operator.** Partitions and their replicas move when a node joins or is lost, through `cluster.rebalancing`, the same watch Dovy-DB uses for its ranges.
- **The storage of a database.** Partitions are logs on Dovy-DB's write-ahead log: checksummed record by record, cut cleanly at a torn tail after a crash, with group commit, tested by crashing at every byte offset.
- **Old data on object storage.** Closed segments move to S3-compatible storage and are still read by consumers that ask for them ([Retention and tiered storage](retention-and-tiered-storage.md)).
- **Fibers, not threads.** Every connection, fetch and replication stream is a fiber, so a node serves many thousands of clients without a thread each.

## Competes with

Apache Kafka and Redpanda. Throughput and latency are measured against Kafka on the same machines and published with the cases Dovy loses.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Stream's documentation.
