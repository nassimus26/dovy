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

This test from the package (`packages/kafka/src/lib_test.dovy`, whose helpers `consumer` and `drain` open a consumer and read a number of records) shows a second member resuming after the first committed two records of four:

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

## The group coordinator (broker, planned)

> **Planned.** This describes the Dovy-Stream broker, which is not built yet.

In the broker, each group's coordinator is the leader of the partition of the internal offsets topic that holds the group, as in Kafka. Committed offsets are records of that topic, replicated by Raft like any other, so they survive the loss of a node. The broker supports Kafka's classic rebalance protocol with the eager and cooperative assignors, static membership (`group.instance.id`) so a restart within the session timeout moves no partition, and the newer consumer rebalance protocol of KIP-848, where the broker computes the assignment.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Stream's documentation.
