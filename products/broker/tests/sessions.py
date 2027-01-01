# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""Fetch sessions (KIP-227) against Dovy-Broker, request by request.

Run a broker, then this script:

    dovy-broker --data /tmp/ds --listen 127.0.0.1:19092 &
    python3 products/broker/tests/sessions.py 127.0.0.1:19092

It speaks Fetch version 7 on a socket of its own: a full fetch that opens
a session, incremental fetches that list nothing new until a record is
produced, a partition forgotten, a wrong epoch and an unknown session.
Exits non-zero on the first failure.
"""

import socket
import struct
import sys
import uuid

from confluent_kafka import Producer
from confluent_kafka.admin import AdminClient, NewTopic


def check(cond, what):
    if not cond:
        print("FAIL:", what)
        sys.exit(1)
    print("ok:", what)


class Conn:
    def __init__(self, host, port):
        self.s = socket.create_connection((host, port))
        self.corr = 0

    def call(self, api, version, body):
        self.corr += 1
        hdr = struct.pack(">hhi", api, version, self.corr) + struct.pack(">h", 4) + b"test"
        msg = hdr + body
        self.s.sendall(struct.pack(">i", len(msg)) + msg)
        n = struct.unpack(">i", self.recv(4))[0]
        data = self.recv(n)
        return data[4:]

    def recv(self, n):
        d = b""
        while len(d) < n:
            chunk = self.s.recv(n - len(d))
            if not chunk:
                raise IOError("closed")
            d += chunk
        return d


def s16(s):
    b = s.encode()
    return struct.pack(">h", len(b)) + b


def fetch_v7(session, epoch, parts, forgotten=()):
    body = struct.pack(">iiiibii", -1, 50, 1, 1 << 20, 0, session, epoch)
    topics = {}
    for t, p, off in parts:
        topics.setdefault(t, []).append((p, off))
    body += struct.pack(">i", len(topics))
    for t, ps in topics.items():
        body += s16(t) + struct.pack(">i", len(ps))
        for p, off in ps:
            body += struct.pack(">iqqi", p, off, -1, 1 << 20)
    ft = {}
    for t, p in forgotten:
        ft.setdefault(t, []).append(p)
    body += struct.pack(">i", len(ft))
    for t, ps in ft.items():
        body += s16(t) + struct.pack(">i", len(ps)) + b"".join(struct.pack(">i", p) for p in ps)
    return body


def parse_fetch_v7(d):
    at = 0
    _throttle, err, session = struct.unpack(">ihi", d[at:at + 10])
    at += 10
    (nt,) = struct.unpack(">i", d[at:at + 4])
    at += 4
    out = []
    for _ in range(nt):
        (ln,) = struct.unpack(">h", d[at:at + 2])
        name = d[at + 2:at + 2 + ln].decode()
        at += 2 + ln
        (np,) = struct.unpack(">i", d[at:at + 4])
        at += 4
        for _ in range(np):
            p, perr, hw, lso, start = struct.unpack(">ihqqq", d[at:at + 30])
            at += 30
            (na,) = struct.unpack(">i", d[at:at + 4])
            at += 4 + max(na, 0) * 16
            (rl,) = struct.unpack(">i", d[at:at + 4])
            at += 4 + max(rl, 0)
            out.append((name, p, perr, hw, max(rl, 0)))
    return err, session, out


def main():
    bootstrap = sys.argv[1] if len(sys.argv) > 1 else "127.0.0.1:19092"
    host, port = bootstrap.split(",")[0].split(":")
    topic = "sess-" + uuid.uuid4().hex[:8]
    admin = AdminClient({"bootstrap.servers": bootstrap})
    for f in admin.create_topics([NewTopic(topic, 2)]).values():
        f.result(30)
    p = Producer({"bootstrap.servers": bootstrap})
    p.produce(topic, b"a", partition=0)
    p.produce(topic, b"b", partition=1)
    p.flush(30)

    c = Conn(host, int(port))
    err, session, parts = parse_fetch_v7(c.call(1, 7, fetch_v7(0, 0, [(topic, 0, 0), (topic, 1, 0)])))
    check(err == 0 and session != 0, "a full fetch with epoch 0 opens a session (%d)" % session)
    check(len(parts) == 2 and all(rl > 0 for _, _, _, _, rl in parts), "the full fetch answers both partitions with records")

    err, s2, parts = parse_fetch_v7(c.call(1, 7, fetch_v7(session, 1, [(topic, 0, 1), (topic, 1, 1)])))
    check(err == 0 and s2 == session, "an incremental fetch keeps the session")
    check(parts == [], "nothing new: the answer lists no partition")

    err, _, parts = parse_fetch_v7(c.call(1, 7, fetch_v7(session, 2, [])))
    check(err == 0 and parts == [], "an incremental fetch naming no partition still reads the session's")

    p.produce(topic, b"c", partition=1)
    p.flush(30)
    err, _, parts = parse_fetch_v7(c.call(1, 7, fetch_v7(session, 3, [])))
    check(len(parts) == 1 and parts[0][1] == 1 and parts[0][4] > 0, "a new record: only its partition is answered")

    err, _, parts = parse_fetch_v7(c.call(1, 7, fetch_v7(session, 4, [(topic, 1, 2)], forgotten=[(topic, 0)])))
    check(err == 0, "a partition forgotten")
    p.produce(topic, b"d", partition=0)
    p.flush(30)
    err, _, parts = parse_fetch_v7(c.call(1, 7, fetch_v7(session, 5, [])))
    check(parts == [], "a forgotten partition is no longer read")

    err, _, _ = parse_fetch_v7(c.call(1, 7, fetch_v7(session, 9, [])))
    check(err == 71, "a wrong epoch is refused (INVALID_FETCH_SESSION_EPOCH)")
    err, _, _ = parse_fetch_v7(c.call(1, 7, fetch_v7(session + 12345, 1, [])))
    check(err == 70, "an unknown session is refused (FETCH_SESSION_ID_NOT_FOUND)")
    err, s3, parts = parse_fetch_v7(c.call(1, 7, fetch_v7(0, -1, [(topic, 0, 0)])))
    check(err == 0 and s3 == 0 and len(parts) == 1, "a fetch without a session still works")
    print("all passed")


if __name__ == "__main__":
    main()
