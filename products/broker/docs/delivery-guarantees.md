# Delivery guarantees

What happens to a record when a producer retries, a broker fails or a consumer crashes, and how to get each of Kafka's guarantees.

| Guarantee | How | Status |
|---|---|---|
| At least once | `acks=all`, producer retries, consumer commits after processing | The `kafka` package today |
| No duplicates from a producer | Idempotent producer: on by default in the `kafka` package | The `kafka` package today |
| Atomic writes to several partitions | Transactional producer: `transactional.id` and `transaction { }` | The `kafka` package today |
| Exactly once from input to output | Transactions with the consumer's offsets inside, read with `isolation.level=read_committed` | The `kafka` package and the Dovy-Broker today, on one node and in a cluster |

## Idempotent producers

Each record carries the producer's id and a sequence number per partition; the broker keeps the last sequence numbers and drops a record it already stored. A retried `send` is therefore stored once. The `kafka` package turns idempotence on unless the settings say `enable.idempotence=false`.

## Transactions

A producer with a `transactional.id` can write to several partitions and topics as one unit: consumers reading with `isolation.level=read_committed` see all of a transaction's records or none. In the `kafka` package, `transaction { }` begins a transaction, runs the body, and commits it when the body returns `Ok`, or aborts it when it returns `Err`. This test from the package shows both:

```kotlin dovy
let p = Producer.open(s).mustOk()          // s has transactional.id
let kept: Result<Int, KafkaError> = p.transaction {
    p.send("ledger", "credit 10")?
    p.send("ledger", "debit 4")?
    Ok(2)
}
let dropped: Result<Int, KafkaError> = p.transaction {
    p.send("ledger", "credit 1000")?
    Err(KafkaError(-143, "_APPLICATION", "refused"))
}
// A read_committed consumer sees "credit 10" and "debit 4" only.
```

A producer without a `transactional.id` refuses `transaction { }` with an error.

## Exactly once in the broker

The broker is its own transaction coordinator, on the same node as the group coordinator (the metadata group's leader in a cluster):

- **State.** Each transactional id's state (producer id, epoch, its partitions and groups, the offsets sent with `TxnOffsetCommit`, and where it stands) is one key of Dovy-DB. In a cluster every change to it is an entry of the metadata's Raft group, applied on every node, so a new coordinator finds each transaction where the old one left it.
- **Fencing.** `InitProducerId` with a transactional id gives a new epoch; an older producer with the same id is refused (`INVALID_PRODUCER_EPOCH`, which clients report as fenced). A transaction still open when that happens is aborted first.
- **Ending.** `EndTxn` moves the transaction to "prepare commit" or "prepare abort", writes a marker (a control batch) to each of its partitions through their leaders, then completes it, storing a commit's offsets with the completion, before it answers. A coordinator that finds a transaction prepared and not completed (its predecessor was lost in between) writes the markers again and completes it.
- **Timeouts.** A transaction open longer than its `transaction.timeout.ms` (at most 15 minutes) is aborted with a new epoch, which fences its producer.
- **Reading.** Each partition knows where every producer's open transaction began; the last stable offset is the first of those, and `read_committed` fetches stop there. Fetches list the aborted transactions that overlap what they return, so consumers skip their records; `read_uncommitted` fetches return everything. `ListOffsets` gives the last stable offset as the end for `read_committed` consumers.

Checked by `products/broker/broker/src/txn_test.dovy` (commit and abort, an open transaction holding `read_committed` readers, fencing, a restart) and `cluster_test.dovy` (a transaction's coordinator lost between two transactions), and by `products/broker/tests/transactions.py`: a confluent-kafka consume-transform-produce copier that aborts every seventh transaction and is replaced each time; every one of 10,000 input records reaches the output exactly once on one node and on three nodes, and exactly once for 40,000 with the coordinator killed (`kill -9`) while the copier runs. Kafka 4.4's `kafka-producer-perf-test.sh --transactional-id` writes 50,000 records in transactions of 200 ms and a `read_committed` console consumer reads them all. franz-go's transactional ETL chain (three topics, consumers joining and leaving, each record checked to pass exactly once) passes against three nodes; it found a marker applied twice by a retried proposal, now refused by the serial each marker carries (see [Clusters](clusters.md)).

*Planned:* the partition checks of KIP-890 (transactions v2), and transactions inside the deterministic simulations, which today check idempotent producers through crashes and partitions ([Clusters](clusters.md)).

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-Broker's documentation.
