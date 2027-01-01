# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""Exactly once against Dovy-Broker, with confluent-kafka (librdkafka).

Run a broker or a cluster, then this script:

    dovy-broker --data /tmp/ds --listen 127.0.0.1:19092 &
    python3 products/broker/tests/transactions.py 127.0.0.1:19092 [RECORDS]

It writes RECORDS records (10,000 by default) to an input topic, then runs
a consume-transform-produce loop: each batch read from the input is
written to an output topic and the input offsets are committed in the
same transaction (`send_offsets_to_transaction`). Every few batches the
copier aborts a transaction, then a new copier with the same
transactional id takes over from the committed offsets. A
`read_committed` consumer must then find every input record exactly once
in the output, and none of the aborted copies. Exits non-zero on the
first failure.
"""

import sys
import uuid

from confluent_kafka import Consumer, Producer, TopicPartition, KafkaException
from confluent_kafka.admin import AdminClient, NewTopic


def check(cond, what):
    if not cond:
        print("FAIL:", what)
        sys.exit(1)
    print("ok:", what)


def main():
    bootstrap = sys.argv[1] if len(sys.argv) > 1 else "127.0.0.1:19092"
    total = int(sys.argv[2]) if len(sys.argv) > 2 else 10000
    tag = uuid.uuid4().hex[:8]
    source, sink, group = "eo-in-" + tag, "eo-out-" + tag, "eo-copier-" + tag
    admin = AdminClient({"bootstrap.servers": bootstrap})
    for f in admin.create_topics([NewTopic(source, 3), NewTopic(sink, 3)]).values():
        f.result(30)

    p = Producer({"bootstrap.servers": bootstrap, "enable.idempotence": True})
    for i in range(total):
        p.produce(source, key=b"%d" % i, value=b"record %d" % i)
        if i % 1000 == 0:
            p.poll(0)
    check(p.flush(60) == 0, "%d input records written" % total)

    aborted = 0
    copied = 0
    rounds = 0
    while True:
        rounds += 1
        c = Consumer({
            "bootstrap.servers": bootstrap,
            "group.id": group,
            "auto.offset.reset": "earliest",
            "enable.auto.commit": False,
            "isolation.level": "read_committed",
        })
        c.subscribe([source])
        tp = Producer({"bootstrap.servers": bootstrap, "transactional.id": "copier-" + tag})
        tp.init_transactions(30)
        batches = 0
        idle = 0
        quit_round = False
        while not quit_round:
            msgs = c.consume(500, 1.0)
            if not msgs:
                idle += 1
                if idle >= 5:
                    break
                continue
            idle = 0
            tp.begin_transaction()
            for m in msgs:
                tp.produce(sink, key=m.key(), value=m.value().replace(b"record", b"copy"))
            batches += 1
            # Every seventh batch is aborted, and the copier is replaced:
            # the next one starts from the committed offsets.
            if batches % 7 == 0:
                # Flushed first, so the aborted copies are in the log.
                tp.flush(30)
                tp.abort_transaction(30)
                aborted += len(msgs)
                quit_round = True
                continue
            tp.send_offsets_to_transaction(c.position(c.assignment()), c.consumer_group_metadata(), 30)
            tp.commit_transaction(30)
            copied += len(msgs)
        c.close()
        if not quit_round:
            break
    print("rounds:", rounds, "copied:", copied, "aborted copies:", aborted)
    check(aborted > 0, "some transactions were aborted")

    reader = Consumer({
        "bootstrap.servers": bootstrap,
        "group.id": "eo-check-" + tag,
        "auto.offset.reset": "earliest",
        "isolation.level": "read_committed",
    })
    reader.subscribe([sink])
    seen = {}
    idle = 0
    while idle < 5:
        msgs = reader.consume(1000, 1.0)
        if not msgs:
            idle += 1
            continue
        idle = 0
        for m in msgs:
            seen[m.key()] = seen.get(m.key(), 0) + 1
    reader.close()
    check(len(seen) == total, "every input record is in the output (%d of %d)" % (len(seen), total))
    check(all(n == 1 for n in seen.values()), "no record is in the output twice")

    dirty = Consumer({
        "bootstrap.servers": bootstrap,
        "group.id": "eo-dirty-" + tag,
        "auto.offset.reset": "earliest",
        "isolation.level": "read_uncommitted",
    })
    dirty.subscribe([sink])
    count = 0
    idle = 0
    while idle < 5:
        msgs = dirty.consume(1000, 1.0)
        if not msgs:
            idle += 1
            continue
        idle = 0
        count += len(msgs)
    dirty.close()
    check(count == total + aborted, "read_uncommitted also sees the aborted copies (%d)" % count)


if __name__ == "__main__":
    main()
