# Topics and partitions

A topic is a named stream of records. It is cut into partitions, and each partition is an ordered, append-only log: records get increasing offsets, and consumers read them in that order. This is Kafka's model, kept exactly, so applications written for Kafka behave the same.

## Records

A record has a key, a value, a timestamp and headers. In the `kafka` package, an incoming record is a `Record(topic, partition, offset, key, value, timestamp)`, with `text` giving the value as UTF-8 when it is text; an outgoing one is `Outgoing(topic, value, key, partition)`.

## Partitions and ordering

- **Order holds within a partition, not across partitions.** A consumer reads each partition in offset order.
- **The key chooses the partition.** Records with the same key go to the same partition (by a hash of the key, as Kafka's default partitioner does), so all the events of one order, one user or one account stay in order. A record with no key is spread over the partitions.
- **More partitions, more parallelism.** A consumer group reads a topic with at most one member per partition, so the number of partitions bounds how many consumers share the work ([Consumer groups](consumer-groups.md)).

## Offsets

An offset is a record's position in its partition, starting at 0. A producer's `send` returns the offset where its record was stored (`Delivered(topic, partition, offset)`); a consumer remembers how far it has read by committing offsets. A consumer with no committed offset starts at the beginning or the end of the partition, as `auto.offset.reset` says (`earliest` or `latest`).

## Replication (works today)

Each partition has a replication factor, up to the number of nodes, and is one Raft group on the cluster runtime ([Clusters](clusters.md)):

- The group's leader takes the partition's writes and appends them to its log; a write is acknowledged with `acks=all` once a majority of the replicas has it on disk, so an acknowledged record survives the loss of any minority of replicas.
- Followers copy the log in order. Metadata reports every replica as in sync, as the Raft group holds the acknowledged records on a majority; tools that read the in-sync set keep working.
- `CreatePartitions` adds partitions to a topic (each a new Raft group, placed like the first ones), and `ElectLeaders` is accepted: Raft elects leaders by itself, so the answer reports each partition's leader as it is.
- When a leader's node is lost, the replicas elect a new one; no acknowledged record is lost and none is exposed that was not acknowledged.
- `acks=1` is accepted, and treated as `acks=all`: Raft has no weaker acknowledgement, and the latency cost is one round trip to the nearest majority, which group commit amortises.

## Creating topics

With the `kafka` package, today, against any Kafka-compatible broker:

```kotlin dovy
let admin = Admin.open(settings)?
admin.createTopic("orders", partitions = 6, replication = 3)?
for t in admin.topics()? {
    print("${t.name}: ${t.partitions} partitions")
}
```

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Stream's documentation.
