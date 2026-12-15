# Delivery guarantees

What happens to a record when a producer retries, a broker fails or a consumer crashes, and how to get each of Kafka's guarantees.

| Guarantee | How | Status |
|---|---|---|
| At least once | `acks=all`, producer retries, consumer commits after processing | The `kafka` package today |
| No duplicates from a producer | Idempotent producer: on by default in the `kafka` package | The `kafka` package today |
| Atomic writes to several partitions | Transactional producer: `transactional.id` and `transaction { }` | The `kafka` package today |
| Exactly once from input to output | Transactions with the consumer's offsets inside, read with `isolation.level=read_committed` | The `kafka` package today, against Kafka; the Dovy-Stream broker planned |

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

## Exactly once (broker, planned)

> **Planned.** This describes the Dovy-Stream broker, which is not built yet.

The broker keeps each transaction's state in a transaction log partition replicated by Raft, writes commit and abort markers into every partition the transaction touched, and serves `read_committed` consumers only up to the last stable offset. A consume-transform-produce loop that commits its input offsets inside its output transaction processes each input record exactly once, across crashes of the producer, the consumer and any minority of brokers. These guarantees are checked in deterministic simulations with crashes and partitions, and by Kafka clients' own transaction tests.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Stream's documentation.
