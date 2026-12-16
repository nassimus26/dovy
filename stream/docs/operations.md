# Operations

What there is to set, watch and plan for when Dovy-Stream runs. Each section says what works today and what is planned.

## Configuration (works today)

A node takes its settings from the command line of `dovy-stream`:

| Option | Default | Meaning |
|---|---|---|
| `--listen HOST:PORT` | `127.0.0.1:9092` | Where clients connect |
| `--advertise HOST` | the listen host | The host clients are told to connect to |
| `--data DIR` | | The directory of the node's Dovy-DB database (required) |
| `--partitions N` | 1 | Partitions of a topic made on first use |
| `--no-auto-create` | | Refuse topics no one created |
| `--no-sync` | | Acknowledge before the log is synced to disk. In a cluster, each partition's Raft log is then synced only when its term changes (votes), not for every entry: an acknowledged record is in the memory of a majority of replicas, as with Kafka's default, so it survives the loss of any minority of nodes, but a power cut of the whole cluster may lose the last records acknowledged |
| `--tier-dir DIR`, `--tier-s3 s3://BUCKET/PREFIX` | | The store of [tiered storage](retention-and-tiered-storage.md) |
| `--node-id N`, `--cluster HOST:PORT`, `--seeds HOST:PORT,...`, `--nodes K` | | A cluster node: its id, where it talks to the others, the nodes to join through, how many nodes the cluster starts with |
| `--join` | | Join a running cluster as a new node, taking replicas from the busiest nodes |
| `--reassign-after SECS` | 30 | How long a node may be lost before its replicas move |

Topic settings are Kafka's and are changed with Kafka's tools (`kafka-configs.sh`, `kafka-topics.sh --alter`) or the `kafka` package's `Admin`: `AlterConfigs` and `IncrementalAlterConfigs` (set, delete, append, subtract) check names and values as Kafka does, and in a cluster go through the metadata group. Dynamic broker settings and group settings are kept in memory on the node that took them. *Planned:* a configuration file and the environment, through Dovy's configuration support, in that order of precedence below the command line; zones for placement.

## Security

**ACLs (works today).** `CreateAcls`, `DescribeAcls` and `DeleteAcls` keep ACLs on topics, groups, the cluster and transactional ids, literal or prefixed, as Kafka's `kafka-acls.sh` manages them, stored in Dovy-DB and replicated through the metadata group. They are enforced as Kafka's StandardAuthorizer does with `allow.everyone.if.no.acl.found=true`: a resource no ACL names is open; once ACLs name it, a request needs an ALLOW that matches and no DENY that matches, and READ, WRITE, DELETE and ALTER imply DESCRIBE. Produce, fetch, metadata, list-offsets and topic creation and deletion are checked; `Metadata`, `DescribeCluster` and `DescribeGroups` report the operations the caller is allowed. As clients connect without authentication, every request comes from `User:ANONYMOUS` at its address.

**SCRAM credentials (works today).** `DescribeUserScramCredentials` and `AlterUserScramCredentials` keep SCRAM-SHA-256 and SCRAM-SHA-512 credentials per user (4,096 to 16,384 iterations, as Kafka requires), stored and replicated like the ACLs, as `kafka-configs.sh --alter --add-config 'SCRAM-SHA-256=[...]'` sets them.

*Planned:* TLS on every listener, SASL authentication with those SCRAM credentials and with OAUTHBEARER, so that ACLs name real principals.

## Monitoring (planned)

Metrics in OpenMetrics format and traces in OpenTelemetry, through Dovy's `metrics` and `otel` packages: produce and fetch rates and latencies, bytes in and out per topic, consumer group lag, Raft leadership changes and replication lag per partition, segments tiered and their upload latency.

## Rolling upgrades (planned)

Nodes are upgraded one at a time. Each binary carries the cluster manifest of Dovy's cluster runtime, so a node refuses calls its build disagrees on instead of misreading them; leadership moves off a node before it stops, so clients see no error.

## Capacity

Disk: the local retention of the partitions a node holds, times their replication factor divided by the number of nodes. Memory: the page cache does the heavy lifting, as with Kafka; the broker's own memory is bounded per connection and per fetch. Network: each acknowledged byte crosses the network once to each follower.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Stream's documentation.
