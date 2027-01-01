# API reference

The `kafka` package, which works today. Its source is [src/packages/kafka](../../../src/packages/kafka), with a comment on every public declaration. It binds librdkafka's C API and waits on librdkafka's event queues by parking the fiber, so a fiber that sends or receives never blocks its carrier thread and no Dovy code runs on librdkafka's threads. Settings are librdkafka's configuration properties, by name.

## Producer

| Member | What it does |
|---|---|
| `Producer.open(settings)` | Opens a producer; idempotence is on unless the settings turn it off; with `transactional.id`, transactions are initialised and `transactional` is true |
| `send(topic, value, key = null, partition = null, timeout = 30s)` | Sends one record and waits for its delivery; returns `Delivered(topic, partition, offset)` |
| `sendAll(records, timeout = 30s)` | Sends a list of `Outgoing` records and waits for all of them, in order |
| `flush(timeout = 30s)` | Waits until every record sent so far is delivered |
| `transaction(timeout = 30s) { ... }` | Begins a transaction, runs the body, commits on `Ok`, aborts on `Err` |
| `close()` | Flushes and closes |

`Outgoing(topic, value: Bytes, key: String? = null, partition: Int? = null)` is a record to send.

## Consumer

| Member | What it does |
|---|---|
| `Consumer.open(settings)` | Opens a consumer in the group of `group.id` |
| `subscribe(topics)` | Joins the group and subscribes to the topics |
| `poll(timeout = 1s)` | The next record, or `null` when none arrives in time; parks the fiber while it waits |
| `commit()` | Commits the offsets of the records returned so far |
| `close()` | Leaves the group and closes |

`Record(topic, partition, offset, key: String?, value: Bytes, timestamp: Int?)` is a record read; `text` is its value as UTF-8, or `null` when it is not text.

## Admin

| Member | What it does |
|---|---|
| `Admin.open(settings)` | Opens an admin client |
| `createTopic(name, partitions = 1, replication = 1, timeout = 30s)` | Creates a topic |
| `deleteTopic(name, timeout = 30s)` | Deletes a topic |
| `topics(timeout = 10s)` | Lists the topics as `TopicInfo(name, partitions)` |
| `close()` | Closes |

## Testing

| Member | What it does |
|---|---|
| `MockCluster.start(brokers = 1)` | Runs librdkafka's mock cluster in the process; `bootstrap` is its address for `bootstrap.servers` |
| `createTopic(name, partitions = 1, replication = 1)` | Creates a topic on the mock cluster |
| `close()` | Stops it |

## Errors and version

`KafkaError(code, name, detail)` is every error, with librdkafka's code and name. `version()` is librdkafka's version.

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-Broker's documentation.
