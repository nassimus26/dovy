# Operations

What there will be to set, watch and plan for when Dovy-Stream runs in production.

> **Planned.** This page describes the broker as it is specified; it is not built yet.

## Configuration

A node takes its settings from a configuration file, the environment and the command line, in that order of precedence, through Dovy's configuration support. Topic settings are Kafka's and are changed with Kafka's tools (`kafka-configs.sh`) or the `kafka` package's `Admin`.

| Setting | Default | Meaning |
|---|---|---|
| `listen` | `0.0.0.0:9092` | Where clients connect; several listeners with TLS and SASL are allowed |
| `data` | | The directory of the node's logs |
| `join` | | The addresses of some members, to join a cluster |
| `zone` | | The node's zone, for placement |
| `default.replication.factor` | 3 | For topics created without one |
| `num.partitions` | 1 | For topics created without a count |
| `tiered.store` | | The object store of [tiered storage](retention-and-tiered-storage.md) |

## Security

TLS on every listener; SASL with SCRAM-SHA-256 and SCRAM-SHA-512, and OAUTHBEARER; ACLs per topic, group and transactional id, managed with Kafka's `kafka-acls.sh`.

## Monitoring

Metrics in OpenMetrics format and traces in OpenTelemetry, through Dovy's `metrics` and `otel` packages: produce and fetch rates and latencies, bytes in and out per topic, consumer group lag, Raft leadership changes and replication lag per partition, segments tiered and their upload latency.

## Rolling upgrades

Nodes are upgraded one at a time. Each binary carries the cluster manifest of Dovy's cluster runtime, so a node refuses calls its build disagrees on instead of misreading them; leadership moves off a node before it stops, so clients see no error.

## Capacity

Disk: the local retention of the partitions a node holds, times their replication factor divided by the number of nodes. Memory: the page cache does the heavy lifting, as with Kafka; the broker's own memory is bounded per connection and per fetch. Network: each acknowledged byte crosses the network once to each follower.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Stream's documentation.
