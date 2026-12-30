# Getting started

This page runs the Dovy-Broker, then produces and consumes with Kafka's own tools and from a Dovy program with the `kafka` package.

## Run the broker

From 0.3.0 the broker is an image (on ghcr.io, quay.io and docker.io, for amd64 and arm64):

```sh
docker run -d -p 9092:9092 -v stream:/data ghcr.io/nassimus26/dovy-broker
```

Or build the `dovy-broker` command from the repository, then start it on a data directory:

```sh
./build.sh stream
dovy build stream/server --release -o dovy-broker
./dovy-broker --data /var/lib/dovy-broker --listen 127.0.0.1:9092
```

| Option | Effect |
|---|---|
| `--data DIR` | Where the broker keeps its log: a Dovy-DB database (required) |
| `--listen HOST:PORT` | Where it listens (`127.0.0.1:9092` by default) |
| `--advertise HOST` | The host clients are told to connect to, when it differs from the one it listens on |
| `--partitions N` | Partitions of a topic made on first use (1) |
| `--user NAME:FILE` | Clients sign in, and `NAME`, with the password in `FILE`, is the administrator who gives the others their rights ([Users and rights](operations.md#users-and-rights-works-today)). Without it, whoever reaches the broker may read and write everything |
| `--no-auto-create` | Refuse topics no one created, as `auto.create.topics.enable=false` does |
| `--no-sync` | Acknowledge a produce before the log is synced (in a cluster, durability then comes from the replicas, as with Kafka; see [Operations](operations.md)) |
| `--write-once` | Write each message to disk once instead of several times. Off by default: a node that has used it cannot go back to a version before 0.6.0 with its data, and it is tested on Linux only so far (see [Operations](operations.md#writing-each-message-once-works-today)) |

Kafka's own tools work against it:

```sh
kafka-topics.sh --bootstrap-server localhost:9092 --create --topic orders --partitions 6
kafka-console-producer.sh --bootstrap-server localhost:9092 --topic orders
kafka-console-consumer.sh --bootstrap-server localhost:9092 --topic orders --group shop --from-beginning
kafka-consumer-groups.sh --bootstrap-server localhost:9092 --describe --group shop
```

Alone, the broker refuses `--replication-factor` above 1; a cluster of nodes replicates each partition by Raft ([Clusters](clusters.md)).

A Dovy program can also run the broker inside itself, on a database it opened:

```kotlin dovy
import dovydb.{Database}
import dovystream.{StreamServer, StreamOptions}

fun main(): Result<Unit> {
    let db = Database.open("stream-data")?
    let server = StreamServer.start(db, StreamOptions(port = 9092))?
    print("serving on ${server.bootstrap}")
    server.close()
    db.close()
    return Ok(())
}
```

## The kafka package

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

## A cluster

Three nodes, each with its own id and cluster port, joined through the first:

```sh
dovy-broker --data /var/lib/ds1 --listen 0.0.0.0:9092 --node-id 1 --cluster 10.0.0.1:7000
dovy-broker --data /var/lib/ds2 --listen 0.0.0.0:9092 --node-id 2 --cluster 10.0.0.2:7000 --seeds 10.0.0.1:7000
dovy-broker --data /var/lib/ds3 --listen 0.0.0.0:9092 --node-id 3 --cluster 10.0.0.3:7000 --seeds 10.0.0.1:7000
kafka-topics.sh --bootstrap-server 10.0.0.1:9092 --create --topic orders --partitions 6 --replication-factor 3
```

[Clusters](clusters.md) says what each node keeps and what happens when one is lost.

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-Broker's documentation.
