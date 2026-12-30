# Operations

What there is to set, watch and plan for when Dovy-Broker runs. Each section says what works today and what is planned.

## Configuration (works today)

A node takes its settings from the command line of `dovy-broker`:

| Option | Default | Meaning |
|---|---|---|
| `--listen HOST:PORT` | `127.0.0.1:9092` | Where clients connect |
| `--advertise HOST` | the listen host | The host clients are told to connect to |
| `--data DIR` | | The directory of the node's Dovy-DB database (required) |
| `--partitions N` | 1 | Partitions of a topic made on first use |
| `--no-auto-create` | | Refuse topics no one created |
| `--no-sync` | | Acknowledge before the log is synced to disk. In a cluster, each partition's Raft log is then synced only when its term changes (votes), not for every entry: an acknowledged record is in the memory of a majority of replicas, as with Kafka's default, so it survives the loss of any minority of nodes, but a power cut of the whole cluster may lose the last records acknowledged |
| `--write-once` | off | Write each message to disk once instead of several times ([Writing each message once](#writing-each-message-once-works-today)). A node that has used it cannot go back to a version before 0.6.0 with its data. Tested on Linux only so far |
| `--tier-dir DIR`, `--tier-s3 s3://BUCKET/PREFIX` | | The store of [tiered storage](retention-and-tiered-storage.md) |
| `--node-id N`, `--cluster HOST:PORT`, `--seeds HOST:PORT,...`, `--nodes K` | | A cluster node: its id, where it talks to the others, the nodes to join through, how many nodes the cluster starts with |
| `--join` | | Join a running cluster as a new node, taking replicas from the busiest nodes |
| `--reassign-after SECS` | 30 | How long a node may be lost before its replicas move |
| `--tls-cert FILE`, `--tls-key FILE` | | Serve clients over TLS 1.3 with this PEM certificate chain (leaf first) and PKCS#8 PEM key (EC P-256 or P-384, RSA, Ed25519): Kafka's `SSL` listener, or `SASL_SSL` with `--sasl` |
| `--user NAME:FILE` | | An administrator: `NAME` signs in with the password in `FILE` and has every right ([Users and rights](#users-and-rights-works-today)). Turns on `--sasl`; repeatable. The password is set if `NAME` has none yet |
| `--sasl` | | Clients authenticate with SASL before any other request: Kafka's `SASL_PLAINTEXT`, or `SASL_SSL` with TLS |
| `--sasl-mechanisms LIST` | `SCRAM-SHA-256,SCRAM-SHA-512,PLAIN` | The mechanisms offered |
| `--super-users LIST` | | Principals allowed everything whatever the ACLs, as Kafka's `super.users`: `User:admin,User:ops` |
| `--acl-default allow\|deny` | `allow`, `deny` with `--sasl` | What a resource no ACL names is: open to everyone or closed, as Kafka's `allow.everyone.if.no.acl.found` |
| `--scram-user NAME:FILE` | | Give `NAME` SCRAM-SHA-256 and SCRAM-SHA-512 credentials for the password in `FILE` if it has none yet (repeatable): the first administrator, as `kafka-storage.sh format --add-scram` makes it |
| `--metrics HOST:PORT` | | Serve [metrics](#monitoring-works-today) at `http://HOST:PORT/metrics` |
| `--drain-timeout SECS` | 30 | On `SIGTERM` or Ctrl-C, how long the node hands its leadership to the others before it stops ([Rolling upgrades](#rolling-upgrades-works-today)) |

Topic settings are Kafka's and are changed with Kafka's tools (`kafka-configs.sh`, `kafka-topics.sh --alter`) or the `kafka` package's `Admin`: `AlterConfigs` and `IncrementalAlterConfigs` (set, delete, append, subtract) check names and values as Kafka does, and in a cluster go through the metadata group. Dynamic broker settings and group settings are kept in memory on the node that took them. *Planned:* a configuration file and the environment, through Dovy's configuration support, in that order of precedence below the command line; zones for placement.

### Writing each message once (works today)

A node keeps a message in its Raft log, so that the replicas agree on it, and in its database, which serves it to readers. By default it writes the message to both, and again when the database puts its tables in order. With `--write-once` the database only notes where the Raft log holds the message: the disk writes each message about once per node, and the node has more time for clients. Clients, topics and the messages between nodes are the same either way.

**Tested on Linux only so far.** Leave it off on macOS and Windows for now.

**There is no way back to a version before 0.6.0.** Such a version (0.5.7 and all earlier ones) cannot read what a node has written with this setting. It refuses to start on that node's data and changes nothing in it. So:

- In a cluster, first [upgrade](#rolling-upgrades-works-today) every node to 0.6.0. Only when all of them run it, and you no longer plan to go back, restart the nodes one at a time with `--write-once`.
- With 0.6.0 you may turn the setting off and on again at any restart, node by node, and lose nothing.
- If you must go back to 0.5 after having used it, give the cluster new, empty 0.5 nodes that `--join` it, and remove the others.

Read more: files `shared-<number>.held` and `shared-<number>.log` in the node's `raft` directory hold messages. The node removes each one itself when nothing in it is needed any more; never delete them by hand, and copy them with the rest when you copy a stopped node's data. On Windows a message is written twice, to the Raft log and to the database's own.

## Security (works today)

**TLS.** With `--tls-cert` and `--tls-key` the node's client port speaks TLS 1.3 only (Dovy's own implementation, `net.tls`): clients set `security.protocol=SSL` (or `SASL_SSL`) and trust the certificate's issuer (`ssl.ca.location` for librdkafka, `ssl.truststore.location` for Java). The port is then TLS for every client: a node has one client listener, so an unencrypted client cannot connect to it. Certificates are read at start; to rotate one, replace the files and restart the nodes one at a time ([Rolling upgrades](#rolling-upgrades-works-today)). Client certificates (mutual TLS) are not asked for yet: clients prove who they are with SASL.

**SASL authentication.** With `--sasl`, a connection may send only `ApiVersions`, `SaslHandshake` and `SaslAuthenticate` until it has authenticated; anything else closes it, as Kafka does. Mechanisms:

| Mechanism | Checked against | Notes |
|---|---|---|
| `SCRAM-SHA-256`, `SCRAM-SHA-512` (RFC 5802, 7677) | The user's SCRAM credentials, kept by `AlterUserScramCredentials` | The password never crosses the network; the server proves it knows the credential too |
| `PLAIN` (RFC 4616) | The same SCRAM credentials: the password is salted and hashed as the credential was, and compared in constant time | The password crosses the network: use it over TLS only (the node warns at start when it is offered without TLS) |

Both `SaslHandshake` versions are answered: version 1 with the messages in `SaslAuthenticate` requests, as current clients do, and version 0 with bare frames, as older ones do. A refused authentication is answered with `SASL_AUTHENTICATION_FAILED` and the connection closed; refusals are counted in the metrics.

### Users and rights (works today)

Start the node with an administrator. From then on every client signs in, and a user may do only what the administrator allows:

```sh
printf 'choose-a-password' > /etc/dovy-broker/admin.password
dovy-broker --data /var/lib/dovy-broker --user admin:/etc/dovy-broker/admin.password
```

Kafka's own tools do the rest. They sign in with a file, `admin.properties`:

```
security.protocol=SASL_PLAINTEXT
sasl.mechanism=SCRAM-SHA-256
sasl.jaas.config=org.apache.kafka.common.security.scram.ScramLoginModule required username="admin" password="choose-a-password";
```

Make a user, then give it rights:

```sh
kafka-configs.sh --bootstrap-server localhost:9092 --command-config admin.properties \
  --alter --entity-type users --entity-name alice \
  --add-config 'SCRAM-SHA-256=[iterations=8192,password=alice-secret]'

# alice reads the topic orders in the group shop
kafka-acls.sh --bootstrap-server localhost:9092 --command-config admin.properties \
  --add --allow-principal User:alice --consumer --topic orders --group shop

# bob writes to every topic whose name starts with orders-
kafka-acls.sh --bootstrap-server localhost:9092 --command-config admin.properties \
  --add --allow-principal User:bob --producer --topic orders- --resource-pattern-type prefixed
```

The console tools take the same kind of file: `--producer.config bob.properties`, `--consumer.config alice.properties`. `kafka-topics.sh --describe` also shows a topic's settings, so it needs `DescribeConfigs` on the topic as well.

`kafka-acls.sh --list` shows the rights, and `--remove` takes them away. A change holds from the next request, also on connections already open; in a cluster, the other nodes follow within moments.

| Right | On a topic | On a group | On the cluster |
|---|---|---|---|
| `Read` | Read records | Join, and commit offsets | |
| `Write` | Write records | | |
| `Create` | Make this topic | | Make any topic |
| `Delete` | Delete the topic or its records | Delete the group or its offsets | |
| `Alter` | Add partitions | | Change rights and passwords: an administrator's right |
| `Describe` | See the topic | See the group | See all groups, rights and users |
| `DescribeConfigs`, `AlterConfigs` | See or change its settings | | See or change broker and group settings |
| `ClusterAction` | | | Hold messages for a transaction of another system, and decide them |
| `All` | All of these | All of these | All of these |

- **What no rule names is closed.** A user with no rights sees no topic, group or transaction, and each request that names one is refused, whether it exists or not.
- **Transactions** need `Write` on the transactional id too (`kafka-acls.sh --add --allow-principal User:bob --operation Write --transactional-id my-id`).
- **A `--deny-principal` rule wins** over any rule that allows.
- **Dovy-DB's user** (`--stream-user`), and the one of `dovy-join-broker`, need `ClusterAction` on the cluster and `Write` on the topics they send to: `kafka-acls.sh --add --allow-principal User:shop --operation ClusterAction --cluster`. Give it to no one else: who holds a message stops the readers behind it.
- **`Read`, `Write`, `Delete` and `Alter` include `Describe`.** `AlterConfigs` includes `DescribeConfigs`.
- **Refusals** carry Kafka's codes: `TOPIC_AUTHORIZATION_FAILED`, `GROUP_AUTHORIZATION_FAILED`, `CLUSTER_AUTHORIZATION_FAILED`, `TRANSACTIONAL_ID_AUTHORIZATION_FAILED`.

**An installation that exists already.** Nothing changes on upgrade: without `--user` or `--sasl` clients connect as before, and may do everything. The node prints a warning when it then listens beyond its own machine. With `--sasl`, users, rights and `--super-users` stay as they were; one thing to know is that the metrics that name groups and topics now ask for a user ([Monitoring](#monitoring-works-today)). To turn sign-in on, make sure clients can be changed at the same time: once a node asks for it, clients that do not sign in are refused.

**In a cluster**, give every node the same `--user`, `--super-users` and `--acl-default`. Users and rights themselves are kept once for the whole cluster.

**Removing a user.** Delete its password with `kafka-configs.sh --delete-config 'SCRAM-SHA-256'` and its rights with `kafka-acls.sh --remove`. It cannot sign in again. A connection it still has open stays open and signed in, so take away its rights too: they are checked on every request, and without them the connection can do nothing.

**Changing a password.** The new password holds from the next sign-in. Connections already open stay open, as with Kafka: when a password is known to someone who should not have it, take away the user's rights until its old connections are closed, or restart the nodes one by one.

**Finer control.** `--user admin:FILE` is short for `--sasl --scram-user admin:FILE --super-users User:admin`. A program that embeds the broker sets `StreamOptions(sasl = true, superUsers = ["User:admin"], allowIfNoAcl = false)` and gives the first password with `addScramUser`. Note `allowIfNoAcl = false`: its default, `true`, leaves open whatever no rule names.

### What each request needs

The rights are Kafka's ACLs, on topics, groups, the cluster and transactional ids, literal or prefixed, kept in Dovy-DB. A resource no ACL names is closed with `--acl-default deny` (the default once clients sign in) and open with `allow` (the default otherwise, where every client is `User:ANONYMOUS`).

| Requests | Needs |
|---|---|
| `Produce` | WRITE on the topic, and WRITE on the transactional id for a transactional batch |
| `Fetch`, `OffsetCommit` (each topic), `TxnOffsetCommit` (each topic), `DescribeProducers` | READ on the topic |
| `Metadata`, `ListOffsets`, `OffsetFetch` (each topic) | DESCRIBE on the topic. A list of all topics leaves out those the caller may not describe |
| `CreateTopics`, topics made on first use | CREATE on the cluster or on the topic |
| `DeleteTopics`, `DeleteRecords` | DELETE on the topic |
| `CreatePartitions` | ALTER on the topic |
| `DescribeConfigs`, `AlterConfigs`, `IncrementalAlterConfigs` | DESCRIBE_CONFIGS or ALTER_CONFIGS on the topic, or on the cluster for broker and group settings |
| `JoinGroup`, `SyncGroup`, `Heartbeat`, `LeaveGroup`, `OffsetCommit` | READ on the group |
| `FindCoordinator`, `DescribeGroups`, `OffsetFetch`, `ListGroups` | DESCRIBE on the group (`ListGroups` lists every group with DESCRIBE on the cluster, else those the caller may describe) |
| `DeleteGroups`, `OffsetDelete` | DELETE on the group |
| `InitProducerId` | WRITE on the transactional id; for an idempotent producer, IDEMPOTENT_WRITE on the cluster or WRITE on any topic (KIP-679) |
| `AddPartitionsToTxn`, `AddOffsetsToTxn`, `EndTxn`, `TxnOffsetCommit` | WRITE on the transactional id (and WRITE on the topics, READ on the group) |
| `DescribeTransactions`, `ListTransactions` | DESCRIBE on the transactional id (topics the caller may not describe are left out) |
| `DescribeAcls`, `DescribeUserScramCredentials` | DESCRIBE on the cluster |
| `CreateAcls`, `DeleteAcls`, `AlterUserScramCredentials`, `ElectLeaders` | ALTER on the cluster |
| `DescribeCluster`, `ApiVersions` | Nothing: the nodes' addresses, which every client needs |

### Between the nodes

The cluster port (`--cluster`) carries Raft and membership traffic without encryption or authentication: keep it on a private network or a VPN between the nodes, never on an interface clients or the internet reach. Users and rights do not protect it, and the node warns at start when it listens beyond its own machine. *Planned:* TLS and a shared cluster secret on the cluster port, in Dovy's cluster runtime, for Dovy-DB, Dovy-Cache and Dovy-Broker at once; OAUTHBEARER; client certificates as principals.

## Monitoring (works today)

`--metrics HOST:PORT` serves the node's metrics at `/metrics` in the Prometheus text format, which Prometheus, Grafana Agent, the OpenTelemetry Collector and VictoriaMetrics scrape as they are. Without sign-in, the page is open to whoever reaches it. Once clients sign in, `dovybroker_consumer_group_lag`, which names groups and topics, is left out unless the scraper signs in too, as a user with `Describe` on the cluster (`basic_auth` in Prometheus); the other metrics name nothing and stay open. The page is plain HTTP: keep it on a private address.

`StreamServer.metricsText()` gives the same text to a program that embeds the broker.

| Metric | Type | What |
|---|---|---|
| `dovybroker_request_seconds{api}` | histogram | Time to answer each request, by API (buckets from 100 µs to 10 s): `rate(..._count)` is the request rate, `histogram_quantile` the latency percentiles |
| `dovybroker_request_bytes_in_total{api}`, `dovybroker_request_bytes_out_total{api}` | counter | Bytes read and written, by API: `Produce` in is what producers send, `Fetch` out what consumers and followers read |
| `dovybroker_connections`, `dovybroker_connections_accepted_total` | gauge, counter | Client connections open now, and accepted since start |
| `dovybroker_sasl_authentication_failures_total` | counter | Authentications refused: a rise is a misconfigured client or someone guessing passwords |
| `dovybroker_topics`, `dovybroker_partitions` | gauge | What the cluster holds |
| `dovybroker_partitions_led` | gauge | Partitions this node leads: summed over the nodes, every partition once; uneven across nodes until leadership moves |
| `dovybroker_partitions_offline` | gauge | Partitions with no known leader: anything above 0 for more than an election (a second or two) needs attention |
| `dovybroker_raft_log_bytes` | gauge | Raft log entries the node's partitions hold until their next snapshot, against `raftLogBudget` (256 MiB) |
| `dovybroker_metadata_leader` | gauge | 1 on the node that leads the metadata and coordinates groups and transactions |
| `dovybroker_consumer_group_lag{group,topic,partition}` | gauge | On the coordinator: records between a group's committed offset and the end of the partition |

Alerts worth having: `dovybroker_partitions_offline > 0` for a minute; the sum of `dovybroker_metadata_leader` over the nodes not 1; consumer lag growing for ten minutes; the 99th percentile of `Produce` latency above what producers' `request.timeout.ms` allows; `up == 0` for a node. *Planned:* traces in OpenTelemetry through Dovy's `otel` package, and per-topic byte rates.

## Rolling upgrades (works today)

**From 0.5.4, don't upgrade node by node.** Stop all nodes, then start them all on the new release, node 1 first ([why](../../release/v0.5.5-upgrading.md#check-first-a-dovy-stream-server)). From 0.5.5 on, upgrade, restart or move a node one at a time:

1. Send the node `SIGTERM` (`systemctl stop`, `kubectl delete pod`, Ctrl-C). It hands the leadership of every Raft group it leads, the metadata's and each partition's, to another live replica (Raft's leadership transfer), waits until it leads nothing or `--drain-timeout` passes, closes its connections and syncs its database. Clients see `NOT_LEADER_OR_FOLLOWER`, refresh their metadata and carry on with the new leaders, with no failed request: a producer writing 5,000 records a second while one of three nodes was stopped this way saw no error, a worst latency of 0.6 s, and every record was read back. A second `SIGTERM` stops it at once. Stopping every node at the same moment is fine too: nodes that stop do not wait for each other.
2. Replace the binary (before 0.6 it was named `dovy-stream`) and start the node again with the same `--data`, `--node-id` and `--cluster`. It rejoins, catches up from the Raft logs of its groups (or a snapshot) and leads again when elections give it groups. Its replicas stay where they are as long as it is back within `--reassign-after` (30 s by default): raise it for upgrades that take longer, or the cluster starts copying its replicas elsewhere.
3. Wait until `dovybroker_partitions_offline` is 0 on every node before the next one. Nodes before 0.6 call it `dovystream_partitions_offline`; newer ones serve every metric under both names.

Nodes of two releases run side by side while the upgrade goes through the cluster. What they exchange is Raft's messages and the commands of the metadata and partition groups, encoded with `encoding.binary`; a release adds a new command only at the end of its enum and never changes one that exists, so an older node reads every command it knows. A newer node may propose a command an older one does not know yet, so features that need one (a new kind of metadata) are used once every node runs the new release; a release that changes a stored format says so in its notes. Downgrading is upgrading to the older release the same way, as long as no feature of the newer one was used.

The nodes of a cluster may start in any order, and all at once: each keeps asking its `--seeds` until it has met them. Give every node the same list, itself included.

### Adding a node

Start it with `--join` once every node of the cluster runs the same release, one node after the other. It takes replicas from the busiest nodes, one at a time. A replica leaves its old node only when the new copy holds every record, so for that time the partition has one replica more than its topic asks for (`kafka-topics.sh --describe` shows it), and the disk holds both copies. If the new node stops during the copy, the old replica stays and the copy goes on when the node is back.

With replication 1, a partition that is being copied needs both nodes: while the new one is down, producers and consumers of that partition wait. Replication 3 has no such wait.

**Upgrading from 0.5.4 or older:** upgrade every node before you add one or move a replica. Those releases remove the old replica before the new copy is complete, and can lose acknowledged records.

## Capacity

Disk: the local retention of the partitions a node holds, times their replication factor divided by the number of nodes. Memory: the page cache does the heavy lifting, as with Kafka; the broker's own memory is bounded per connection and per fetch. Network: each acknowledged byte crosses the network once to each follower.

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-Broker's documentation.
