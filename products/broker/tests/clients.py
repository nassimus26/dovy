# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""Dovy-Broker against Kafka clients other than the `kafka` package.

Run a broker, then this script:

    dovy-broker --data /tmp/ds --listen 127.0.0.1:19092 &
    python3 products/broker/tests/clients.py 127.0.0.1:19092

It drives the broker with kafka-python (a client written from Kafka's
protocol in pure Python, sharing no code with librdkafka) and with
confluent-kafka (librdkafka from Python), each in its own topics and
groups, and exits non-zero on the first failure.
"""

import sys
import time
import uuid


def check(cond, what):
    if not cond:
        print("FAIL:", what)
        sys.exit(1)
    print("ok:", what)


def eventually(test, seconds=5.0):
    """Whether test() turns true within `seconds`. In a cluster, as with
    Kafka, a node learns of a new or deleted topic shortly after the node
    that answered the request: a client may ask another one first."""
    end = time.time() + seconds
    while True:
        if test():
            return True
        if time.time() > end:
            return False
        time.sleep(0.1)


def kafka_python(bootstrap):
    from kafka import KafkaAdminClient, KafkaConsumer, KafkaProducer, TopicPartition
    from kafka.admin import NewTopic

    topic = "kp-" + uuid.uuid4().hex[:8]
    admin = KafkaAdminClient(bootstrap_servers=bootstrap)
    admin.create_topics([NewTopic(topic, num_partitions=3, replication_factor=1)])
    check(eventually(lambda: topic in admin.list_topics()), "kafka-python: topic created and listed")

    producer = KafkaProducer(bootstrap_servers=bootstrap, acks="all", linger_ms=5)
    futures = [producer.send(topic, key=b"k%d" % i, value=b"v%d" % i) for i in range(300)]
    producer.flush()
    metas = [f.get(timeout=10) for f in futures]
    check(len({m.partition for m in metas}) == 3, "kafka-python: keyed records spread over 3 partitions")

    group = "g-" + topic
    consumer = KafkaConsumer(
        topic,
        bootstrap_servers=bootstrap,
        group_id=group,
        auto_offset_reset="earliest",
        enable_auto_commit=False,
        consumer_timeout_ms=10000,
    )
    seen = []
    for msg in consumer:
        seen.append(msg.value)
        if len(seen) == 300:
            break
    check(sorted(seen) == sorted(b"v%d" % i for i in range(300)), "kafka-python: a group reads all 300 records")
    consumer.commit()
    committed = sum(consumer.committed(TopicPartition(topic, p)) or 0 for p in range(3))
    check(committed == 300, "kafka-python: offsets committed and fetched back")
    ends = consumer.end_offsets([TopicPartition(topic, p) for p in range(3)])
    check(sum(ends.values()) == 300, "kafka-python: end offsets")
    begins = consumer.beginning_offsets([TopicPartition(topic, p) for p in range(3)])
    check(sum(begins.values()) == 0, "kafka-python: beginning offsets")
    consumer.close()

    listed = admin.list_groups() if hasattr(admin, "list_groups") else admin.list_consumer_groups()
    groups = [g[0] if isinstance(g, tuple) else getattr(g, "group_id", g) for g in listed]
    check(group in str(groups), "kafka-python: the group is listed")
    describe = admin.describe_groups if hasattr(admin, "describe_groups") else admin.describe_consumer_groups
    described = describe([group])
    check(group in str(described), "kafka-python: the group is described")
    admin.delete_topics([topic])
    check(eventually(lambda: topic not in admin.list_topics()), "kafka-python: topic deleted")
    admin.close()
    producer.close()


def confluent(bootstrap):
    from confluent_kafka import Consumer, Producer
    from confluent_kafka.admin import AdminClient, NewTopic

    topic = "ck-" + uuid.uuid4().hex[:8]
    admin = AdminClient({"bootstrap.servers": bootstrap})
    for _, f in admin.create_topics([NewTopic(topic, num_partitions=2, replication_factor=1)]).items():
        f.result(10)
    check(topic in admin.list_topics(timeout=10).topics, "confluent-kafka: topic created")

    delivered = []
    producer = Producer({"bootstrap.servers": bootstrap, "enable.idempotence": True, "compression.type": "lz4"})
    for i in range(1000):
        producer.produce(topic, value=b"x" * 100 + str(i).encode(), key=str(i % 10), on_delivery=lambda e, m: delivered.append(e))
        producer.poll(0)
    producer.flush(10)
    check(len(delivered) == 1000 and all(e is None for e in delivered), "confluent-kafka: 1000 idempotent lz4 records delivered")

    consumer = Consumer({
        "bootstrap.servers": bootstrap,
        "group.id": "g-" + topic,
        "auto.offset.reset": "earliest",
    })
    consumer.subscribe([topic])
    got = 0
    deadline = time.time() + 20
    while got < 1000 and time.time() < deadline:
        msgs = consumer.consume(500, 1.0)
        got += sum(1 for m in msgs if m.error() is None)
    check(got == 1000, "confluent-kafka: compressed batches read back")
    consumer.close()


if __name__ == "__main__":
    bootstrap = sys.argv[1] if len(sys.argv) > 1 else "127.0.0.1:9092"
    kafka_python(bootstrap)
    confluent(bootstrap)
    print("all passed")
