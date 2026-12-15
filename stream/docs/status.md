# Status

Dovy-Stream, step 5.3 of the [roadmap](../../spec/roadmap.md), is planned: 0% of its broker is built (checked on 2026-12-15). It comes after the compiler written in Dovy (Phase 4, about 97%), which has priority, and reuses the cluster runtime, consensus and write-ahead log that Dovy-DB already runs on.

## Works today

| Feature | Where | Tested by |
|---|---|---|
| The Kafka client: producers with idempotence and transactions, consumers in groups with committed offsets, topic administration, librdkafka's mock cluster | `packages/kafka` | `packages/kafka/src/lib_test.dovy` |
| What the broker will run on: SWIM membership, Raft with thousands of groups per node (`cluster.consensus`, `RaftHost`), replicated state machines, `cluster.rebalancing`, deterministic simulation, the `objectstore` package | `std/cluster`, `std/objectstore` | Dovy-DB's cluster tests and the conformance suite |

## Planned, in order

| Item | Weight |
|---|---|
| The broker: topics as partitioned logs on Dovy-DB's write-ahead log, replicated by Raft, reassigned when a node joins or is lost; Kafka's wire protocol (produce, fetch, metadata, admin, consumer groups with rebalancing and committed offsets); retention by time and size; log compaction | 45% |
| Guarantees: idempotent and transactional producers, exactly-once reads with transactions, tiered storage to object storage, and the `kafka` package tested against the broker | 35% |
| Simulated fault runs replayable from a seed; Kafka clients' test suites run against it; benchmarks against Kafka published with the cases Dovy loses; this documentation completed | 20% |

## Done when

Existing Kafka clients run their own test suites against a three-node cluster that loses a node and keeps serving, and gains a node and rebalances onto it without stopping; simulated fault runs pass; the benchmarks against Kafka are published.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Stream's documentation.
