# Topics and partitions

A topic is a named stream of records. It is cut into partitions, and each partition is an ordered, append-only log: records get increasing offsets, and consumers read them in that order. This is Kafka's model, kept exactly, so applications written for Kafka behave the same.

## Records

A record has a key, a value, a timestamp and headers. In the `kafka` package, an incoming record is a `Record(topic, partition, offset, key, value, timestamp)`, with `text` giving the value as UTF-8 when it is text; an outgoing one is `Outgoing(topic, value, key, partition)`.

### Avro values and a schema registry

The broker stores a record's bytes as the producer wrote them and never decodes them, so the format of a value is the programs' choice. For compact, typed values that can change between releases, the standard library has Apache Avro (`avro`): a value's schema is derived from its Dovy type, the value is written with no field names or tags, and a reader of another version of the type reads it by the writer's schema.

```kotlin dovy
import avro
import avro.registry.{SchemaRegistry}

value Payment(pub id: Int, pub amount: f64, pub currency: String = "EUR")

fun sendPayment(registry: SchemaRegistry, p: Payment): Result<Bytes, avro.AvroError> {
    // The schema of `Payment` is registered once under `payments-value`;
    // the message is a zero byte, the schema's id and the Avro bytes.
    return avro.serialize(registry, "payments", p)
}

fun readPayment(registry: SchemaRegistry, value: Bytes): Result<Payment, avro.AvroError> =
    avro.deserialize<Payment>(registry, value)
```

`SchemaRegistry("http://localhost:8081")` is a client of the Confluent Schema Registry API, so these messages are the ones Kafka's Avro serializers in Java, Python and Go write and read. Without a registry, `avro.encode(p)` and `avro.decode<Payment>(bytes)` write and read the bare Avro bytes, and `avro.decodeAs<Payment>(bytes, writerSchema)` reads what another version wrote. Dovy-Broker does not serve the registry API itself yet; run a registry beside it.

### Records only their writers and readers can read

Like Kafka, the broker encrypts connections (TLS, see [Operations](operations.md)) and stores what it is sent. A record that must stay secret from the broker, its disks, its tiered storage and its backups is sealed by the producer and opened by the consumer, with `crypto.records`:

```kotlin dovy
import crypto
import crypto.records.{RecordCipher}

// The topic's name is authenticated with the record: a sealed record
// copied to another topic does not open.
fun seal(cipher: RecordCipher, value: Bytes): Bytes = cipher.seal(value, "payments".bytes())

fun open(cipher: RecordCipher, sealed: Bytes): Result<Bytes, crypto.CryptoError> =
    cipher.open(sealed, "payments".bytes())
```

`RecordCipher.of("payments-2026", key)` takes a 32-byte key from a key service or `crypto.random(32)`; each record is sealed with AES-256-GCM under a key of its own, derived from that key and a random salt, and is 35 bytes and the key's name longer than its plaintext. `cipher.rotatedTo("payments-2027", newKey)` seals new records under a new key and still opens the old ones. Keys (and a compacted topic's tombstones) stay in the clear, so the broker still partitions and compacts by key.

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

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-Broker's documentation.
