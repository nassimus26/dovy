# Getting started

This page starts with what works today, producing and consuming from a Dovy program with the `kafka` package, and then shows how the Dovy-Stream broker will be run.

## The kafka package (works today)

The package binds librdkafka, the C library Kafka clients of many languages wrap. Install it, then depend on the package:

```sh
brew install librdkafka        # macOS
sudo apt install librdkafka-dev   # Debian and Ubuntu
```

```toml
[dependencies]
kafka = { path = "packages/kafka" }
```

Settings are librdkafka's configuration properties, by name. Every call that waits parks its fiber, never a thread, and returns a `Result`.

### Produce

```kotlin dovy
import kafka.*

fun main(): Result<Unit, KafkaError> {
    var settings: Map<String, String> = Map()
    settings["bootstrap.servers"] = "localhost:9092"
    let p = Producer.open(settings)?
    let d = p.send("orders", "tea", key = "ada")?
    print("stored at ${d.topic}/${d.partition}@${d.offset}")
    p.sendAll([Outgoing("orders", "cake".bytes(), "bob"), Outgoing("orders", "jam".bytes())])?
    p.close()
    return Ok(Unit)
}
```

`send` returns once the record is stored, with its partition and offset. Idempotence is on unless the settings turn it off, so a retried send is never stored twice.

### Consume

```kotlin dovy
import kafka.*

fun main(): Result<Unit, KafkaError> {
    var settings: Map<String, String> = Map()
    settings["bootstrap.servers"] = "localhost:9092"
    settings["group.id"] = "shop"
    settings["auto.offset.reset"] = "earliest"
    let c = Consumer.open(settings)?
    c.subscribe(["orders"])?
    while true {
        let r = c.poll(30s)? ?? break
        print("${r.key ?? "-"}: ${r.text ?? "?"} at ${r.offset}")
    }
    c.close()
    return Ok(Unit)
}
```

`poll` parks the fiber until a record arrives or the timeout passes, then returns `null`. Offsets are committed automatically unless `enable.auto.commit` is `false`; then `commit()` commits them ([Consumer groups](consumer-groups.md)).

### Test without a broker

`MockCluster.start(brokers)` runs librdkafka's mock cluster inside the process, so tests need no broker. This is how the package's own tests run (`packages/kafka/src/lib_test.dovy`, where `mustOk` is a helper that fails the test on an error):

```kotlin dovy
test "a producer's records reach a consumer group, keyed and in order" {
    let cluster = MockCluster.start().mustOk()
    cluster.createTopic("orders", 1).mustOk()
    var s: Map<String, String> = Map()
    s["bootstrap.servers"] = cluster.bootstrap
    let p = Producer.open(s).mustOk()
    let first = p.send("orders", "tea", key = "ada").mustOk()
    assert first.offset == 0
    p.close()
    cluster.close()
}
```

## The broker (planned)

> **Planned.** The commands below describe the broker as it is specified; they do not run yet.

```sh
dovy-stream --listen 0.0.0.0:9092 --data /var/lib/dovy-stream
dovy-stream --listen 0.0.0.0:9092 --data /var/lib/dovy-stream --join node1:7000,node2:7000,node3:7000
```

Kafka's own tools work against it:

```sh
kafka-topics.sh --bootstrap-server localhost:9092 --create --topic orders --partitions 6 --replication-factor 3
kafka-console-producer.sh --bootstrap-server localhost:9092 --topic orders
```

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Stream's documentation.
