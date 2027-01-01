# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""User rights against Dovy-Broker, with confluent-kafka (librdkafka).

Run a broker with an administrator, or a cluster whose nodes all have the
same one, then this script:

    printf 'admin-secret' > /tmp/admin.password
    dovy-broker --data /tmp/ds --listen 127.0.0.1:19092 --user admin:/tmp/admin.password &
    python3 products/broker/tests/rights.py 127.0.0.1:19092 admin admin-secret

The administrator makes two users and gives them rights; each then does
what it may, is refused what it may not, and sees only the names it may
see. Exits non-zero on the first failure.
"""

import sys
import time
import uuid

from confluent_kafka import Consumer, KafkaError, KafkaException, Producer, TopicPartition
from confluent_kafka.admin import (
    AclBinding, AclBindingFilter, AclOperation, AclPermissionType, AdminClient, ConfigResource,
    NewPartitions, NewTopic, ResourcePatternType, ResourceType, ScramCredentialInfo, ScramMechanism,
    UserScramCredentialUpsertion,
)


def check(cond, what):
    if not cond:
        print("FAIL:", what)
        sys.exit(1)
    print("ok:", what)


def eventually(test, seconds=10.0):
    """A change of rights reaches every node of a cluster shortly after the
    one that answered the request."""
    end = time.time() + seconds
    while not test():
        if time.time() > end:
            return False
        time.sleep(0.2)
    return True


def code_of(call):
    """The error a call or a future ends with, or None."""
    try:
        r = call()
        for f in (r.values() if isinstance(r, dict) else []):
            f.result(15)
        return None
    except KafkaException as e:
        return e.args[0].code()


def main():
    bootstrap = sys.argv[1] if len(sys.argv) > 1 else "127.0.0.1:19092"
    admin_name = sys.argv[2] if len(sys.argv) > 2 else "admin"
    admin_password = sys.argv[3] if len(sys.argv) > 3 else "admin-secret"
    tag = uuid.uuid4().hex[:8]
    orders, secret, group = "orders-" + tag, "secret-" + tag, "shop-" + tag
    writer, reader = "writer-" + tag, "reader-" + tag

    def settings(user, password, **more):
        s = {
            "bootstrap.servers": bootstrap, "security.protocol": "SASL_PLAINTEXT",
            "sasl.mechanism": "SCRAM-SHA-256", "sasl.username": user, "sasl.password": password,
            "log_level": 0,
        }
        s.update({k.replace("_", "."): v for k, v in more.items()})
        return s

    def allow(user, kind, name, op, pattern=ResourcePatternType.LITERAL, permission=AclPermissionType.ALLOW):
        return AclBinding(kind, name, pattern, "User:" + user, "*", op, permission)

    admin = AdminClient(settings(admin_name, admin_password))
    check(code_of(lambda: admin.create_topics([NewTopic(orders, 1), NewTopic(secret, 1)])) is None, "the administrator creates topics")
    check(code_of(lambda: admin.alter_user_scram_credentials([
        UserScramCredentialUpsertion(u, ScramCredentialInfo(ScramMechanism.SCRAM_SHA_256, 8192), (u + "-pw").encode())
        for u in (writer, reader)])) is None, "the administrator makes users")

    def produce(user, topic, text=b"x", **more):
        p = Producer(settings(user, user + "-pw", message_timeout_ms=8000, **more))
        got = []
        try:
            p.produce(topic, text, on_delivery=lambda err, msg: got.append(err))
        except KafkaException as e:
            return e.args[0].code()
        p.flush(12)
        return got[0].code() if got and got[0] is not None else None if got else "no answer"

    def names(user):
        return set(AdminClient(settings(user, user + "-pw")).list_topics(timeout=10).topics)

    check(eventually(lambda: code_of(lambda: names(writer)) is None), "a new user signs in")
    check(names(writer) == set(), "a new user sees no topic")
    check(produce(writer, orders, enable_idempotence=False) == KafkaError.TOPIC_AUTHORIZATION_FAILED, "a new user may not write")
    check(code_of(lambda: AdminClient(settings(writer, "wrong")).list_topics(timeout=3)) is not None, "a wrong password is refused")

    check(code_of(lambda: admin.create_acls([
        allow(writer, ResourceType.TOPIC, orders, AclOperation.WRITE),
        allow(reader, ResourceType.TOPIC, "orders-", AclOperation.READ, ResourcePatternType.PREFIXED),
        allow(reader, ResourceType.GROUP, group, AclOperation.READ),
    ])) is None, "the administrator gives rights")
    check(eventually(lambda: orders in names(writer)), "a user sees the topic it may write")
    check(secret not in names(writer) and secret not in names(reader), "and not the others")
    check(produce(writer, orders, b"tea", enable_idempotence=True) is None, "the writer writes, with idempotence on")
    check(produce(writer, secret, enable_idempotence=False) == KafkaError.TOPIC_AUTHORIZATION_FAILED, "the writer may not write elsewhere")
    check(produce(reader, orders, enable_idempotence=False) == KafkaError.TOPIC_AUTHORIZATION_FAILED, "the reader may not write")

    def read(user, topic, in_group):
        c = Consumer(settings(user, user + "-pw", group_id=in_group, auto_offset_reset="earliest", enable_auto_commit=False))
        c.subscribe([topic])
        end = time.time() + 15
        out = "nothing"
        while time.time() < end:
            m = c.poll(0.5)
            if m is None:
                continue
            if m.error():
                out = m.error().code()
                if out == KafkaError.COORDINATOR_NOT_AVAILABLE:
                    continue
                break
            out = m.value()
            c.commit(m, asynchronous=False)
            break
        c.close()
        return out

    check(read(reader, orders, group) == b"tea", "the reader reads in its group and commits")
    check(read(reader, orders, "other-" + tag) == KafkaError.GROUP_AUTHORIZATION_FAILED, "the reader may not use another group")
    check(read(reader, secret, group) == KafkaError.TOPIC_AUTHORIZATION_FAILED, "the reader may not read another topic")
    check(read(writer, orders, group) == KafkaError.GROUP_AUTHORIZATION_FAILED, "the writer may not read in the group")

    # Without a group: a partition read directly.
    c = Consumer(settings(writer, writer + "-pw", group_id="none", auto_offset_reset="earliest", enable_auto_commit=False))
    c.assign([TopicPartition(orders, 0, 0)])
    got = [m for m in (c.poll(1) for _ in range(5)) if m is not None]
    check(all(m.error() for m in got) and KafkaError.TOPIC_AUTHORIZATION_FAILED in [m.error().code() for m in got], "the writer may not read the topic directly")
    c.close()

    limited = AdminClient(settings(reader, reader + "-pw"))
    everything = AclBindingFilter(ResourceType.ANY, None, ResourcePatternType.ANY, None, None, AclOperation.ANY, AclPermissionType.ANY)
    denied = {
        "create a topic": (lambda: limited.create_topics([NewTopic("new-" + tag, 1)]), KafkaError.TOPIC_AUTHORIZATION_FAILED),
        "delete a topic": (lambda: limited.delete_topics([orders]), KafkaError.TOPIC_AUTHORIZATION_FAILED),
        "add partitions": (lambda: limited.create_partitions([NewPartitions(orders, 4)]), KafkaError.TOPIC_AUTHORIZATION_FAILED),
        "delete records": (lambda: limited.delete_records([TopicPartition(orders, 0, 1)]), KafkaError.TOPIC_AUTHORIZATION_FAILED),
        "read a topic's settings": (lambda: limited.describe_configs([ConfigResource(ConfigResource.Type.TOPIC, orders)]), KafkaError.TOPIC_AUTHORIZATION_FAILED),
        "give itself rights": (lambda: limited.create_acls([allow(reader, ResourceType.TOPIC, secret, AclOperation.ALL)]), KafkaError.CLUSTER_AUTHORIZATION_FAILED),
        "take rights away": (lambda: limited.delete_acls([everything]), KafkaError.CLUSTER_AUTHORIZATION_FAILED),
        "change a password": (lambda: limited.alter_user_scram_credentials([UserScramCredentialUpsertion(admin_name, ScramCredentialInfo(ScramMechanism.SCRAM_SHA_256, 8192), b"mine")]), KafkaError.CLUSTER_AUTHORIZATION_FAILED),
        "delete a group": (lambda: limited.delete_consumer_groups([group]), KafkaError.GROUP_AUTHORIZATION_FAILED),
    }
    for what, (call, want) in denied.items():
        got = code_of(call)
        check(got == want, f"a limited user may not {what} ({got})")
    # librdkafka gives an empty list where the broker answered with a refusal.
    try:
        rights = limited.describe_acls(everything).result(15)
    except KafkaException:
        rights = []
    check(rights == [] and len(admin.describe_acls(everything).result(15)) >= 3, "a limited user may not read the rights")
    check({g.group_id for g in limited.list_consumer_groups().result(10).valid} == {group}, "a limited user lists its group only")

    p = Producer(settings(writer, writer + "-pw", transactional_id="txn-" + tag))
    try:
        p.init_transactions(10)
        got = None
    except KafkaException as e:
        got = e.args[0].code()
    check(got == KafkaError.TRANSACTIONAL_ID_AUTHORIZATION_FAILED, "a transactional id needs a right of its own")

    check(code_of(lambda: admin.create_acls([allow(reader, ResourceType.TOPIC, orders, AclOperation.READ, permission=AclPermissionType.DENY)])) is None, "the administrator refuses one topic")
    check(eventually(lambda: read(reader, orders, group) == KafkaError.TOPIC_AUTHORIZATION_FAILED), "a DENY wins over an ALLOW")

    check(code_of(lambda: admin.delete_acls([AclBindingFilter(ResourceType.ANY, None, ResourcePatternType.ANY, "User:" + u, None, AclOperation.ANY, AclPermissionType.ANY) for u in (writer, reader)])) is None, "the administrator takes the rights away")
    check(eventually(lambda: names(writer) == set()), "and the user sees nothing again")
    check(code_of(lambda: admin.delete_topics([orders, secret])) is None, "the administrator deletes the topics")
    print("all passed")


if __name__ == "__main__":
    main()
