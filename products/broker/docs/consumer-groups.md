# Consumer groups

Consumers that share a `group.id` share the work of reading a topic: each partition is read by one member of the group at a time, and the group remembers how far it has read in committed offsets, so a member that restarts, or another that takes its place, resumes where the group stopped.

## Joining a group (works today)

```kotlin dovy
var s: Map<String, String> = Map()
s["bootstrap.servers"] = "localhost:9092"
s["group.id"] = "audit"
s["auto.offset.reset"] = "earliest"
s["enable.auto.commit"] = "false"
let c = Consumer.open(s)?
c.subscribe(["events"])?
```

`subscribe` joins the group. The group's coordinator assigns partitions to members, and assigns them again when a member joins, leaves or stops sending heartbeats for `session.timeout.ms`.

## Committing offsets (works today)

- **Automatically**, by default: offsets of the records `poll` returned are committed in the background.
- **By hand**, with `enable.auto.commit` set to `false`: `commit()` commits the offsets of the records returned so far. Commit after the records are processed, and a crash before the commit makes the next member read them again: at-least-once delivery.

This test from the package (`src/packages/kafka/src/lib_test.dovy`, whose helpers `consumer` and `drain` open a consumer and read a number of records) shows a second member resuming after the first committed two records of four:

```kotlin dovy
let a = consumer(cluster, "audit", autoCommit = false)
a.subscribe(["events"]).mustOk()
let firstTwo = drain(a, 2)          // e0, e1
a.commit().mustOk()
a.close()
let b = consumer(cluster, "audit", autoCommit = false)
b.subscribe(["events"]).mustOk()
let next = drain(b, 2)              // e2, e3
```

## The group coordinator (works today)

On one node, the node coordinates every group. In a cluster, the coordinator is the leader of the metadata group, the Raft group every node belongs to, and committed offsets are written through that group, so they survive the loss of any minority of nodes; a group request sent to another node gets `NOT_COORDINATOR`, and the client finds the coordinator again, as it does with Kafka.

A group's membership is written through the metadata group too, each time the group settles (its members have their assignment, or it has none): its generation, protocol, leader and each member with its assignment. When the coordinator changes, the new one starts from that record, as Kafka's coordinator reloads a group from `__consumer_offsets`: members keep their ids and generation and go on heartbeating, and a rebalance that was under way when the old coordinator went is started again. On one node the record is kept in the database, so a restart keeps the groups too.

Clients look for Kafka's internal topic `__consumer_offsets`: `Metadata` lists it, marked internal, with one partition led by the coordinator. The offsets themselves are in the metadata group; reading that topic is not offered.

The broker follows the rules of Kafka 4's coordinator for classic groups:

- **Membership.** A member joins, the group waits up to the longest `max.poll.interval.ms` of its members for every member to join again, the leader computes the assignment (eager or cooperative, whatever the clients use) and `SyncGroup` hands it out. A member that sends no heartbeat for `session.timeout.ms` is removed, and the others rebalance. Only heartbeats keep a session alive: an offset commit does not. A member of the current generation may commit while the group prepares a rebalance (it is giving up its partitions), not once the new generation is being formed (`REBALANCE_IN_PROGRESS`).
- **Static membership** (KIP-345, `group.instance.id`). A member that restarts within its session takes its old place under a new member id, with no rebalance when the group is stable; the old member id is fenced (`FENCED_INSTANCE_ID`). A static member that closes does not leave: its partitions wait for it until its session ends.
- **Offsets kept by the group.** Commits carry their leader epoch, which `OffsetFetch` returns. The admin client's commits (generation -1, `AlterConsumerGroupOffsets`) are accepted only while the group has no members (`UNKNOWN_MEMBER_ID` otherwise).
- **Administration.** `DeleteGroups` removes an empty group and its offsets (`NON_EMPTY_GROUP` while it has members); `OffsetDelete` removes a group's offsets for topics it no longer reads (`GROUP_SUBSCRIBED_TO_TOPIC` otherwise); `DescribeGroups` shows each member's client id, host, instance id and assignment. A group's settings (`consumer.session.timeout.ms`, `consumer.heartbeat.interval.ms`) are listed by `DescribeConfigs` and changed by `IncrementalAlterConfigs`.

*Planned:* the consumer protocol of KIP-848 (`ConsumerGroupHeartbeat`), where the broker computes the assignment; clients use the classic protocol meanwhile, as they do by default.

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-Broker's documentation.
