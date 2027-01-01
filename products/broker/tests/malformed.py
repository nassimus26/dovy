# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""Requests no client writes, against a running broker: false lengths,
counts and tagged fields, before and after sign-in, and records that are
not what their batch says. The broker must drop or refuse each one, keep
no work running for it, log no failed task, and go on serving.

    python3 malformed.py dovy-broker [seed]

starts the broker itself (Linux: the CPU it uses is read from /proc).
"""

import os
import random
import socket
import struct
import subprocess
import sys
import tempfile
import time

PASSWORD = "malformed-secret"
FAILED = []


def check(name, ok, detail=""):
    print(("ok    " if ok else "FAIL  ") + name + ("" if ok else f": {detail}"))
    if not ok:
        FAILED.append(name)


def uv(n):
    """An unsigned varint; negative numbers take ten bytes."""
    n &= (1 << 64) - 1
    out = bytearray()
    while n > 127:
        out.append(n & 127 | 128)
        n >>= 7
    out.append(n)
    return bytes(out)


def zz(n):
    return uv((n << 1) ^ (n >> 63))


def cstr(s):
    return uv(len(s) + 1) + s


def frame(api, version, body, flexible):
    p = struct.pack(">hhih", api, version, 7, 1) + b"x" + (b"\0" if flexible else b"") + body
    return struct.pack(">i", len(p)) + p


class Client:
    def __init__(self, port, sign_in=False):
        self.s = socket.create_connection(("127.0.0.1", port))
        self.s.settimeout(2)
        if sign_in:
            assert self.ask(17, 1, struct.pack(">h", 5) + b"PLAIN", False)
            token = b"\0admin\0" + PASSWORD.encode()
            assert self.ask(36, 0, struct.pack(">i", len(token)) + token, False)[4:6] == b"\0\0"

    def read(self, n):
        out = b""
        while len(out) < n:
            piece = self.s.recv(n - len(out))
            if not piece:
                return None
            out += piece
        return out

    def ask(self, api, version, body, flexible):
        """The answer; None when the broker closed; "late" for neither."""
        try:
            self.s.sendall(frame(api, version, body, flexible))
            head = self.read(4)
            return None if head is None else self.read(struct.unpack(">i", head)[0])
        except socket.timeout:
            return "late"
        except OSError:
            return None

    def close(self):
        self.s.close()


def crc32c(data):
    table = crc32c.table
    c = 0xFFFFFFFF
    for b in data:
        c = table[(c ^ b) & 255] ^ (c >> 8)
    return c ^ 0xFFFFFFFF


crc32c.table = []
for _n in range(256):
    for _ in range(8):
        _n = (_n >> 1) ^ (0x82F63B78 if _n & 1 else 0)
    crc32c.table.append(_n)


def batch(length=None, ts=0, off=0, key=1, base=1000, newest=1000, codec=0, raw=None):
    rec = b"\0" + zz(ts) + zz(off) + zz(key) + b"k" + zz(1) + b"v" + zz(0)
    body = raw if raw is not None else zz(len(rec) if length is None else length) + rec
    tail = struct.pack(">hiqqqhii", codec, 0, base, newest, -1, -1, -1, 1) + body
    return struct.pack(">qiibI", 0, len(tail) + 9, 0, 2, crc32c(tail)) + tail


def produce_body(topic, records):
    # Produce, version 9: no transaction, acks -1, five seconds.
    part = struct.pack(">i", 0) + uv(len(records) + 1) + records + b"\0"
    return b"\0" + struct.pack(">hi", -1, 5000) + uv(2) + cstr(topic) + uv(2) + part + b"\0" + b"\0"


def cpu(pid):
    f = open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split()
    return (int(f[11]) + int(f[12])) / os.sysconf("SC_CLK_TCK")


def idle(pid):
    """Whether the broker rests once nobody asks anything."""
    time.sleep(0.5)
    a = cpu(pid)
    time.sleep(1.5)
    used = (cpu(pid) - a) / 1.5
    return used < 0.5, f"{used:.2f} cores busy"


def main():
    server = sys.argv[1]
    seed = int(sys.argv[2]) if len(sys.argv) > 2 else 1
    dice = random.Random(seed)
    tmp = tempfile.mkdtemp(prefix="malformed-")
    with open(f"{tmp}/password", "w") as f:
        f.write(PASSWORD)
    os.chmod(f"{tmp}/password", 0o600)
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    log = open(f"{tmp}/log", "w+")
    broker = subprocess.Popen([server, "--data", f"{tmp}/data", "--listen", f"127.0.0.1:{port}", "--user", f"admin:{tmp}/password"], stdout=log, stderr=log)
    try:
        for _ in range(100):
            try:
                Client(port).close()
                break
            except OSError:
                time.sleep(0.1)
        run(port, broker, dice)
        check("the broker still runs", broker.poll() is None)
        log.flush()
        log.seek(0)
        wrong = [l for l in log.read().splitlines() if "failed:" in l or "overflow" in l or "out of" in l]
        check("no task of the broker failed", not wrong, f"{len(wrong)} lines, first: {wrong[:1]}")
    finally:
        broker.kill()
        broker.wait()
    print(f"seed {seed}: {len(FAILED)} failed")
    sys.exit(1 if FAILED else 0)


HUGE = [1 << 31, (1 << 62), (1 << 63) - 1, 1 << 63, (1 << 64) - 1, 200]


def run(port, broker, dice):
    # Before sign-in.
    answers = []
    for n in HUGE:
        for api, version, body in [
            (18, 3, uv(n) + b"abc"),
            (18, 3, cstr(b"a") + cstr(b"1") + uv(1) + uv(0) + uv(n)),
            (18, 3, cstr(b"a") + cstr(b"1") + uv(n)),
            (36, 2, uv(n) + b"abc"),
            (36, 2, uv(1) + uv(1) + uv(0) + uv(n)),
            (36, 2, uv(1) + uv(n)),
        ]:
            c = Client(port)
            answers.append(c.ask(api, version, body, True))
            c.close()
    check("false lengths before sign-in close the connection", all(a is None for a in answers), answers)
    ok, detail = idle(broker.pid)
    check("nothing keeps running for them", ok, detail)

    # Records that are not what their batch says, in a compacted topic,
    # whose batches the broker opens; then a search by time.
    admin = Client(port, sign_in=True)
    topic = cstr(b"kept") + struct.pack(">ih", 1, 1) + uv(1) + uv(2) + cstr(b"cleanup.policy") + cstr(b"compact") + b"\0" + b"\0"
    made = admin.ask(19, 5, uv(2) + topic + struct.pack(">ib", 5000, 0) + b"\0", True)
    check("a topic is made", made not in (None, "late"), made)
    top, low = (1 << 63) - 1, -(1 << 63)
    answers = []
    for records in [
        batch(), batch(length=top), batch(length=low), batch(length=-9), batch(off=top), batch(off=-1), batch(key=top),
        batch(ts=top), batch(ts=low, base=-5), batch(base=low, newest=low), batch(base=top, newest=top, ts=1),
        batch(codec=2, raw=b"\xff" * 12 + b"\1"), batch(codec=3, raw=b"\x04\x22\x4d\x18" + b"\xff" * 30),
        batch(codec=1, raw=b"\x1f\x8b" + b"\xff" * 30), batch(codec=4, raw=b"\x28\xb5\x2f\xfd" + b"\xff" * 30),
    ]:
        answers.append(admin.ask(0, 9, produce_body(b"kept", records), True))
    check("every false batch is answered", all(a not in (None, "late") for a in answers), answers)
    answers = []
    for stamp in [0, 1, 5000, top, low, -1, -2, -3]:
        body = struct.pack(">ib", -1, 0) + uv(2) + cstr(b"kept") + uv(2) + struct.pack(">iiq", 0, -1, stamp) + b"\0\0\0"
        answers.append(admin.ask(2, 7, body, True))
    check("a search by time is answered", all(a not in (None, "late") for a in answers), answers)
    admin.close()

    # Chance: bodies of bytes and of varints for every request, signed in.
    # Those that wait for others (joining a group) may take their time.
    late = asked = 0
    c = None
    flexible_from = {0: 9, 1: 12, 2: 6, 3: 9, 8: 8, 9: 6, 10: 3, 11: 6, 12: 4, 13: 4, 14: 4, 15: 5, 16: 3, 17: 99, 18: 3, 19: 5, 20: 4, 21: 2, 22: 2,
                     24: 3, 25: 3, 26: 3, 28: 3, 29: 2, 30: 2, 31: 2, 32: 4, 33: 2, 35: 2, 36: 2, 37: 2, 42: 2, 43: 2, 44: 1, 47: 99, 50: 0, 51: 0, 60: 0, 61: 0, 65: 0, 66: 0}
    end = time.time() + 20
    while time.time() < end:
        api = dice.choice(list(flexible_from))
        version = dice.randrange(0, 14)
        pieces = []
        for _ in range(dice.randrange(1, 14)):
            pieces.append(dice.choice([
                lambda: uv(dice.choice(HUGE + [0, 1, 2, 3, 5])),
                lambda: cstr(b"kept"),
                lambda: bytes(dice.randrange(256) for _ in range(dice.randrange(9))),
                lambda: struct.pack(">i", dice.choice([-1, 0, 1, 2, 2147483647, -2147483648])),
                lambda: struct.pack(">q", dice.choice([0, -1, 1, top, low])),
                lambda: struct.pack(">h", 4) + b"kept",
            ])())
        if c is None:
            c = Client(port, sign_in=True)
        a = c.ask(api, version, b"".join(pieces), version >= flexible_from[api])
        asked += 1
        if a is None or a == "late":
            late += a == "late"
            c.close()
            c = None
    if c is not None:
        c.close()
    print(f"      {asked} requests by chance, {late} still waiting after two seconds")
    ok, detail = idle(broker.pid)
    check("nothing keeps running for requests by chance", ok, detail)
    c = Client(port, sign_in=True)
    a = c.ask(3, 9, uv(0) + b"\1\0\0" + b"\0", True)
    check("the broker still answers", a not in (None, "late"), a)


main()
