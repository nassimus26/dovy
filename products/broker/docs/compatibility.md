# Compatibility

The Kafka protocol APIs the broker answers. The goal is that existing Kafka clients run their own test suites against it unchanged; an API not listed is reported as unsupported in `ApiVersions`, so clients that probe for it fall back as they would with an older Kafka.

## Answered today

The broker answers these APIs, in the versions listed (`ApiVersions` tells clients the same). Every version listed is read and written in full.

| API | Versions | Notes |
|---|---|---|
| `Produce` | 3 to 11 | Record batches of message format 2, any compression, kept as the producer wrote them; idempotent producers' retries are recognised and not stored twice; `message.timestamp.type=LogAppendTime` stamps batches with the broker's time; records without a key refused on compacted topics (`INVALID_RECORD`, with the records named); `acks=0` gets no answer, as in Kafka |
| `Fetch` | 4 to 12 | Waits up to `max_wait_ms` for `min_bytes`, woken by the next produce; always returns at least one whole batch; `read_committed` stops at the last stable offset and lists the aborted transactions; incremental fetch sessions (KIP-227): a consumer names only the partitions that changed, and the answer carries only the partitions with news (up to 1,000 sessions per node, the least recently used evicted first) |
| `ListOffsets` | 1 to 10 | Earliest, latest (the last stable offset for `read_committed`), the first record with the newest timestamp, the first record at or after a time (looked up record by record inside a batch), and the earliest local and latest tiered offsets (the same as the log's start while nothing is tiered) |
| `Metadata` | 0 to 12 | Topics made on first use unless turned off (and allowed by the ACLs); the operations the caller may do on each topic and on the cluster; topic IDs are not given out yet (all zero), so APIs that name topics by ID (`Fetch` 13 and later, `Produce` 12 and later) are not offered |
| `OffsetCommit`, `OffsetFetch` | 2 to 9, 1 to 9 | Offsets kept in Dovy-DB with their leader epoch; several groups in one `OffsetFetch` from version 8; the admin client's commits only while the group is empty |
| `FindCoordinator` | 0 to 6 | Groups and transactions, which have the same coordinator; several keys in one request from version 4 |
| `JoinGroup`, `SyncGroup`, `Heartbeat`, `LeaveGroup` | 0 to 9, 0 to 5, 0 to 4, 0 to 5 | The classic group protocol, with rebalancing, session timeouts and static membership (KIP-345) ([Consumer groups](consumer-groups.md)) |
| `DescribeGroups`, `ListGroups` | 0 to 5, 0 to 5 | `ListGroups` filters by state and by type (every group here is a classic one); `DescribeGroups` gives static members' instance ids and the operations the caller may do |
| `DeleteGroups`, `OffsetDelete` | 0 to 2, 0 | An empty group and its offsets; a group's offsets for topics it no longer reads |
| `ApiVersions` | 0 to 4 | |
| `CreateTopics`, `DeleteTopics`, `DeleteRecords` | 2 to 7, 1 to 6, 0 to 2 | The replication factor asked for, up to the number of nodes; settings checked by name and value as Kafka does; `CreateTopics` answers with the topic's partitions, replication factor and settings |
| `CreatePartitions` | 0 to 3 | More partitions for a topic, with the replica placement asked for or chosen by the cluster |
| `InitProducerId` | 0 to 4 | Idempotent and transactional producers; a transactional id gets a new epoch, which fences the producer before it; a producer recovering from an error (version 3) is fenced if another took its id |
| `AddPartitionsToTxn`, `AddOffsetsToTxn`, `EndTxn`, `TxnOffsetCommit` | 0 to 3 each | Transactions, with commit and abort markers written to every partition before `EndTxn` answers ([Delivery guarantees](delivery-guarantees.md)) |
| `DescribeConfigs` | 1 to 4 | A topic's settings and Kafka's defaults for the rest; a broker's main settings and dynamic ones; a group's settings |
| `AlterConfigs`, `IncrementalAlterConfigs` | 0 to 2, 0 to 1 | Topic settings (set, delete, append to and subtract from lists), checked as Kafka checks them; dynamic broker and group settings |
| `ElectLeaders` | 0 to 2 | Accepted: Raft elects leaders by itself, so the answer reports each partition as led |
| `CreateAcls`, `DescribeAcls`, `DeleteAcls` | 1 to 3 each | Literal and prefixed ACLs on topics, groups, the cluster and transactional ids, enforced as Kafka's StandardAuthorizer does ([Operations](operations.md)) |
| `DescribeUserScramCredentials`, `AlterUserScramCredentials` | 0, 0 | SCRAM-SHA-256 and SCRAM-SHA-512 credentials kept per user, the ones SASL checks |
| `SaslHandshake`, `SaslAuthenticate` | 0 to 1, 0 to 2 | SASL authentication with `--sasl`: SCRAM-SHA-256, SCRAM-SHA-512 and PLAIN; version 0 of the handshake with bare frames for older clients ([Operations](operations.md#security-works-today)) |
| `DescribeCluster` | 0 to 1 | The brokers, the cluster id and the controller (the metadata group's leader), to every client that has signed in |
| `ListTransactions`, `DescribeTransactions` | 0 to 2, 0 | What `kafka-transactions.sh list` and `describe` show: filters by state, producer id, duration and transactional id pattern; only the coordinator lists, so each transaction is listed once |
| `DescribeProducers` | 0 | The producers that wrote to a partition, their epoch, last sequence and open transaction's first offset (`kafka-transactions.sh describe-producers`, `find-hanging`) |

Every API is read and written in its flexible versions of KIP-482 (compact encodings and tagged fields) as well as the older ones, with codecs generated from Kafka 4.4's own message schemas (`products/broker/tools/kafka_messages.py` writes `products/broker/broker/src/messages.dovy`), every field and tagged field included. The versions that belong to Kafka's second transaction protocol (KIP-890: `InitProducerId` 5, `EndTxn` 4 and later) and to topic IDs are not offered yet; clients use the versions before them. In a cluster, a produce, fetch or list-offsets sent to a node that does not lead the partition gets `NOT_LEADER_OR_FOLLOWER`, and a group request sent to a node that does not coordinate gets `NOT_COORDINATOR`, so clients find the right node as they do with Kafka. The consumer protocol of KIP-848 (`ConsumerGroupHeartbeat`) is next; clients use the classic protocol meanwhile, as they do by default.

## Clients checked

| Client | How | Result |
|---|---|---|
| librdkafka 2.3 through Dovy's `kafka` package | `products/broker/broker/src/server_test.dovy`: topics, idempotent producers, keyed records over partitions, two consumers of a group sharing partitions and one taking all when the other leaves, offsets and the log across a restart, retention | Passes |
| kafka-python 3.0 (written from the protocol in Python, sharing no code with librdkafka) | `products/broker/tests/clients.py`: admin, keyed produce, a group reading 300 records, commits, end and beginning offsets, groups listed and described, topics deleted | Passes |
| confluent-kafka 2.16 (librdkafka from Python) | `products/broker/tests/clients.py`: 1,000 idempotent lz4-compressed records produced and read back; `products/broker/tests/transactions.py`: exactly once through a consume-transform-produce copier with aborted transactions, on one node and on three with the coordinator killed | Passes |
| Fetch sessions, from raw requests | `products/broker/tests/sessions.py`: `Fetch` 7 written by hand: a session opened, incremental fetches that name nothing and get only new data, partitions added and forgotten, a wrong epoch and an unknown session refused, a session closed | Passes |
| librdkafka 2.16's own test suite (`tests/`, `TEST_KAFKA_VERSION=4.0.0`) | Against one node: 82 tests pass, all but 0103 (it needs three brokers) and 0109 (a timing test of the client that passes when run alone). Against three `dovy-broker` processes: all 85 pass. With node 3 killed partway and a fourth node joining later: 82 pass, and the two others ask for three replicas while two nodes are alive, which Kafka refuses too. The tests left out (0155 to 0158, 0170 to 0186, 0190) are about the share groups of KIP-932, which the broker does not offer | Passes |
| franz-go's own test suite (`pkg/kgo`, Go) | Against three `dovy-broker` processes at the suite's default of 500,000 records per chain: every test passes, in 12 minutes, including the group and transactional ETL chains that check each record is read exactly once through three topics while consumers join, leave and rebalance (with `KGO_TEST_RECORDS=50000`, 77 seconds). Run from the built test binary, `TestOptValuesCoversEveryOption` needs franz-go's source tree beside it | Passes |
| Authentication and ACLs | confluent-kafka 2.16 over `SASL_PLAINTEXT` and `SASL_SSL` (TLS 1.3): SCRAM-SHA-256, SCRAM-SHA-512 and PLAIN, a wrong password refused, a user denied until an ACL allows it, ACLs changed only by a super user; `kcat` with librdkafka 2.3 (which repeats its nonce in SCRAM's last message, as Kafka's broker accepts too); `products/broker/broker/src/security_test.dovy` with librdkafka 2.3 and the SCRAM exchange step by step | Passes |
| Kafka 4.4's Java client and tools | `kafka-topics.sh` (create, list, describe), `kafka-console-producer.sh`, `kafka-console-consumer.sh` in a group, `kafka-consumer-groups.sh --describe`, `kafka-get-offsets.sh`, `kafka-producer-perf-test.sh` (also with `--transactional-id`), `kafka-consumer-perf-test.sh`, `kafka-transactions.sh` (`list`, `describe`, `describe-producers`, `find-hanging`), `kafka-cluster.sh` (`cluster-id`, `list-endpoints`), `kafka-broker-api-versions.sh`, against one node and against three with one killed | Passes |

## The full surface

The APIs the broker is specified to answer once it is complete.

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

## Clients to check

Kafka's Java client, librdkafka (and with it the clients of Python, Go, .NET and Dovy's own `kafka` package), franz-go and KafkaJS, each with its own test suite; Kafka Connect and Kafka Streams applications; the command-line tools shipped with Kafka.

## What differs from Kafka

| Difference | Why |
|---|---|
| `acks=1` is acknowledged like `acks=all` | Raft acknowledges only once a majority has a record ([Topics and partitions](topics-and-partitions.md)) |
| Manual partition reassignment is a hint | The cluster places replicas by itself ([Clusters](clusters.md)) |
| No ZooKeeper or KRaft controller endpoints | Metadata is replicated inside the cluster |

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-Broker's documentation.
