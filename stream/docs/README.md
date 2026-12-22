# Dovy-Stream documentation

The documentation of Dovy-Stream, the event-streaming broker written in Dovy, step 5.3 of the [roadmap](../../spec/roadmap.md). The same pages are on the website at [dovy.cc/dovy-stream](https://dovy.cc/dovy-stream/index.html).

Dovy-Stream is being built. Its broker runs today as one node or as a cluster: Kafka's wire protocol over partitions stored in Dovy-DB and replicated by Raft, with consumer groups, committed offsets, idempotent producers, transactions with exactly once, retention and log compaction, and replicas that move by themselves when nodes come and go, fetch sessions, every API in Kafka's flexible versions, tiered storage to a directory or S3, TLS, SASL authentication (SCRAM and PLAIN) with ACLs checked on every API, Prometheus metrics, orderly shutdown for rolling upgrades, and the admin APIs of Kafka's tools. It is tested with librdkafka's own test suite, kafka-python, confluent-kafka and Kafka's own Java client and tools, and by simulated fault runs replayable from a seed. The Kafka client for Dovy programs, the `kafka` package, works too. Every page marks what is planned.

| Part | Covers | Status |
|---|---|---|
| [Overview](overview.md) | What Dovy-Stream is and how it is built | Written |
| [Getting started](getting-started.md) | Running the broker; producing and consuming with the `kafka` package and Kafka's tools | Written |
| [Topics and partitions](topics-and-partitions.md) | Logs, offsets, keys, ordering, replication | Written |
| [Consumer groups](consumer-groups.md) | Membership, rebalancing, committed offsets | Written |
| [Delivery guarantees](delivery-guarantees.md) | At least once, idempotent producers, transactions, exactly once | Written |
| [Clusters](clusters.md) | Running a cluster, Raft per partition, reassignment when nodes come and go | Written |
| [Retention and tiered storage](retention-and-tiered-storage.md) | Retention by time and size, compaction, object storage | Written |
| [Operations](operations.md) | Configuration, security, monitoring, upgrades | Written (monitoring and upgrades planned) |
| [Compatibility](compatibility.md) | The Kafka protocol APIs it answers, and the clients checked | Written |
| [API reference](api-reference.md) | The `kafka` package | Written |
| [Status](status.md) | What is done and what is left | Written |

## Licence

This documentation is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like Dovy's specification and documentation: anyone may read, share, translate and adapt it for non-commercial use, with attribution and under the same licence, and commercial use (a paid book, course or training built on it) needs a commercial licence ([COMMERCIAL-LICENSE.md](../../COMMERCIAL-LICENSE.md)). Dovy-Stream's code is licensed like the compiler, under the MIT License or the Apache License 2.0.
