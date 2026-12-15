# Compatibility

The Kafka protocol APIs the broker answers. The goal is that existing Kafka clients run their own test suites against it unchanged; an API not listed is reported as unsupported in `ApiVersions`, so clients that probe for it fall back as they would with an older Kafka.

> **Planned.** This is the protocol surface specified for the broker, which is not built yet.

## APIs

| Group | APIs |
|---|---|
| Discovery | `ApiVersions`, `Metadata`, `DescribeCluster` |
| Producing | `Produce` (with idempotence and transactions), `InitProducerId` |
| Fetching | `Fetch` (with `read_committed`, incremental fetch sessions and fetch from the closest replica), `ListOffsets`, `OffsetForLeaderEpoch` |
| Consumer groups | `FindCoordinator`, `JoinGroup`, `SyncGroup`, `Heartbeat`, `LeaveGroup`, `OffsetCommit`, `OffsetFetch`, `OffsetDelete`, `DescribeGroups`, `ListGroups`, `DeleteGroups`, `ConsumerGroupHeartbeat` (KIP-848) |
| Transactions | `AddPartitionsToTxn`, `AddOffsetsToTxn`, `EndTxn`, `TxnOffsetCommit`, `DescribeTransactions`, `ListTransactions` |
| Topics | `CreateTopics`, `DeleteTopics`, `CreatePartitions`, `DeleteRecords` |
| Configuration | `DescribeConfigs`, `AlterConfigs`, `IncrementalAlterConfigs` |
| Reassignment | `AlterPartitionReassignments`, `ListPartitionReassignments`, `ElectLeaders` (accepted; placement is automatic) |
| Security | `SaslHandshake`, `SaslAuthenticate`, `CreateAcls`, `DeleteAcls`, `DescribeAcls`, `DescribeUserScramCredentials`, `AlterUserScramCredentials` |
| Logs | `DescribeLogDirs`, `DescribeProducers` |

## Clients checked

Kafka's Java client, librdkafka (and with it the clients of Python, Go, .NET and Dovy's own `kafka` package), franz-go and KafkaJS, each with its own test suite; Kafka Connect and Kafka Streams applications; the command-line tools shipped with Kafka.

## What differs from Kafka

| Difference | Why |
|---|---|
| `acks=1` is acknowledged like `acks=all` | Raft acknowledges only once a majority has a record ([Topics and partitions](topics-and-partitions.md)) |
| Manual partition reassignment is a hint | The cluster places replicas by itself ([Clusters](clusters.md)) |
| No ZooKeeper or KRaft controller endpoints | Metadata is replicated inside the cluster |

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Stream's documentation.
