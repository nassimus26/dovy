# Dovy-Stream documentation

The documentation of Dovy-Stream, the event-streaming broker written in Dovy, step 5.3 of the [roadmap](../../spec/roadmap.md). The same pages are on the website at [dovy.cc/dovy-stream](https://dovy.cc/dovy-stream/index.html).

Dovy-Stream is planned: its broker is built after the compiler written in Dovy (Phase 4), on the cluster runtime, consensus and write-ahead log that Dovy-DB already uses. What exists today is the Kafka client, the `kafka` package, which these pages document as working. Every page marks what is planned.

| Part | Covers | Status |
|---|---|---|
| [Overview](overview.md) | What Dovy-Stream is and how it is built | Written |
| [Getting started](getting-started.md) | Producing and consuming with the `kafka` package today; running the broker tomorrow | Written |
| [Topics and partitions](topics-and-partitions.md) | Logs, offsets, keys, ordering, replication | Written |
| [Consumer groups](consumer-groups.md) | Membership, rebalancing, committed offsets | Written |
| [Delivery guarantees](delivery-guarantees.md) | At least once, idempotent producers, transactions, exactly once | Written |
| [Clusters](clusters.md) | Raft per partition, reassignment when nodes come and go | Written (planned feature) |
| [Retention and tiered storage](retention-and-tiered-storage.md) | Retention by time and size, compaction, object storage | Written (planned feature) |
| [Operations](operations.md) | Configuration, monitoring, upgrades | Written (planned feature) |
| [Compatibility](compatibility.md) | The Kafka protocol APIs it answers | Written (planned feature) |
| [API reference](api-reference.md) | The `kafka` package | Written |
| [Status](status.md) | What is done and what is left | Written |

## Licence

This documentation is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like Dovy's specification and documentation: anyone may read, share, translate and adapt it for non-commercial use, with attribution and under the same licence, and commercial use (a paid book, course or training built on it) needs a commercial licence ([COMMERCIAL-LICENSE.md](../../COMMERCIAL-LICENSE.md)). Dovy-Stream's code is licensed like the compiler, under the MIT License or the Apache License 2.0.
