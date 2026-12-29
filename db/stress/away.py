# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Nodes that go away and come back: frozen, cut off, or very slow.

    python3 away.py db DOVY_DB [--faults LIST] [--seed N] [--lost-after S]
    python3 away.py stream DOVY_STREAM [--faults LIST] [--seed N] [--lost-after S]

Three nodes run as processes while clients write. A fault is `freeze`
(SIGSTOP), `cut` (its packets to and from the other nodes are dropped, with
iptables, as root) or `slow` (stopped nine tenths of the time), and lasts
the seconds after the colon, `freeze:5`. Each goes to a node the seed
chooses, and no node is started again. After each, every node must serve
again, and at the end nothing acknowledged may be missing.

Needs psycopg, or confluent-kafka.
"""
import argparse, os, random, signal, socket, subprocess, sys, tempfile, threading, time

ap = argparse.ArgumentParser()
ap.add_argument("what", choices=["db", "stream"])
ap.add_argument("binary")
ap.add_argument("--faults", default="freeze:4,cut:4,slow:6,freeze:9,cut:9")
ap.add_argument("--seed", type=int, default=1)
ap.add_argument("--lost-after", type=int, default=5, help="the grace before a lost node's copies move")
ap.add_argument("--wait", type=int, default=60, help="the longest a node may take to serve again")
a = ap.parse_args()
rng = random.Random(a.seed)
root = tempfile.mkdtemp(prefix="away-")
GROUP = 47110


def port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


serve, inner = [port() for _ in range(3)], [port() for _ in range(3)]
procs = []
for i in range(3):
    cmd = [a.binary, "--data", f"{root}/{i+1}", "--listen", f"127.0.0.1:{serve[i]}", "--node-id", str(i + 1),
           "--cluster", f"127.0.0.1:{inner[i]}", "--nodes", "3"]
    cmd += ["--lost-after" if a.what == "db" else "--reassign-after", str(a.lost_after)]
    if i:
        cmd += ["--seeds", f"127.0.0.1:{inner[0]}"]
    procs.append(subprocess.Popen(cmd, stdout=open(f"{root}/{i+1}.log", "w"), stderr=subprocess.STDOUT,
                                  preexec_fn=lambda g=GROUP + i: os.setgid(g)))
    time.sleep(1)


def cut(i, on):
    rule = ["OUTPUT", "-o", "lo", "-p", "tcp", "-m", "owner", "--gid-owner", str(GROUP + i),
            "-m", "multiport", "--ports", ",".join(map(str, inner)), "-j", "DROP"]
    subprocess.run(["iptables", "-A" if on else "-D"] + rule, check=on, stderr=None if on else subprocess.DEVNULL)


def finish(code):
    stop.set()
    for i, p in enumerate(procs):
        cut(i, False)
        p.kill()
    os._exit(code)


stop, lock, acked = threading.Event(), threading.Lock(), set()
signal.signal(signal.SIGTERM, lambda *_: finish(2))


def fault(kind, seconds, i):
    p = procs[i]
    if kind == "freeze":
        p.send_signal(signal.SIGSTOP)
        time.sleep(seconds)
        p.send_signal(signal.SIGCONT)
    elif kind == "cut":
        cut(i, True)
        time.sleep(seconds)
        cut(i, False)
    else:
        end = time.time() + seconds
        while time.time() < end:
            p.send_signal(signal.SIGSTOP)
            time.sleep(0.45)
            p.send_signal(signal.SIGCONT)
            time.sleep(0.05)


if a.what == "db":
    import psycopg

    def connect(i):
        return psycopg.connect(host="127.0.0.1", port=serve[i], user="dovy", dbname="dovy", autocommit=True, connect_timeout=3)

    def try_node(i, n):
        with connect(i) as c:
            c.execute("set statement_timeout = 5000")
            c.execute("insert into notes(id, by) values (%s, %s)", (f"probe-{n}-{i}", i))
        with lock:
            acked.add(f"probe-{n}-{i}")

    def client(k):
        n = 0
        while not stop.is_set():
            try:
                with connect(k % 3) as c:
                    c.execute("set statement_timeout = 5000")
                    while not stop.is_set():
                        n += 1
                        c.execute("insert into notes(id, by) values (%s, %s)", (f"{k}-{n}", k))
                        with lock:
                            acked.add(f"{k}-{n}")
            except psycopg.Error:
                time.sleep(0.05)

    def prepare():
        with connect(0) as c:
            c.execute("create table if not exists notes(id text primary key, by int)")

    def kept(i):
        with connect(i) as c:
            return [r[0] for r in c.execute("select id from notes").fetchall()]
else:
    from confluent_kafka import Consumer, Producer, TopicPartition
    from confluent_kafka.admin import AdminClient, NewTopic
    boot = ",".join(f"127.0.0.1:{p}" for p in serve)

    def note(err, msg):
        if err is None:
            with lock:
                acked.add(msg.value().decode())

    def try_node(i, n):
        # The node itself must name three live brokers, and every partition
        # all three copies in sync.
        md = AdminClient({"bootstrap.servers": f"127.0.0.1:{serve[i]}", "log_level": 0}).list_topics("notes", timeout=5)
        parts = md.topics["notes"].partitions.values()
        if len(md.brokers) != 3 or any(len(p.isrs) != 3 or p.leader < 1 for p in parts):
            raise RuntimeError(f"{len(md.brokers)} brokers, in sync {[p.isrs for p in parts]}")

    def client(k):
        p = Producer({"bootstrap.servers": boot, "enable.idempotence": True, "linger.ms": 5, "log_level": 0})
        n = 0
        while not stop.is_set():
            n += 1
            try:
                p.produce("notes", f"{k}-{n}".encode(), on_delivery=note)
            except BufferError:
                pass
            p.poll(0.002)
        p.flush(30)

    def prepare():
        ad = AdminClient({"bootstrap.servers": boot, "log_level": 0})
        ad.create_topics([NewTopic("notes", 6, 3)])["notes"].result(20)

    def kept(i):
        c = Consumer({"bootstrap.servers": boot, "group.id": "check", "enable.partition.eof": False, "log_level": 0})
        out = []
        for part in range(6):
            t = TopicPartition("notes", part, 0)
            _, end = c.get_watermark_offsets(t, timeout=20)
            c.assign([t])
            at = 0
            while at < end:
                m = c.poll(20)
                if m is None:
                    raise RuntimeError(f"partition {part} stops at {at} of {end}")
                if m.error() is None:
                    out.append(m.value().decode())
                    at = m.offset() + 1
        return out


def until(what, limit, body):
    began = time.time()
    while True:
        try:
            body()
            return time.time() - began
        except Exception as e:
            if time.time() - began > limit:
                print(f"FAIL: {what} after {limit} s: {str(e).strip()}; logs in {root}")
                finish(1)
            time.sleep(0.2)


until("no cluster", 60, prepare)
threads = [threading.Thread(target=client, args=(k,), daemon=True) for k in range(6)]
for t in threads:
    t.start()
time.sleep(2)
for n, f in enumerate(a.faults.split(",")):
    kind, seconds = f.split(":")
    i = rng.randrange(3)
    before = len(acked)
    fault(kind, float(seconds), i)
    during = len(acked) - before
    took = max(until(f"node {k + 1} does not serve, {f} of node {i + 1}", a.wait, lambda k=k: try_node(k, n)) for k in range(3))
    print(f"node {i + 1} {kind} {seconds} s: {during} writes meanwhile, every node serves {took:.1f} s after", flush=True)
stop.set()
for t in threads:
    t.join(40)
bad = False
for again in range(2):
    for i in range(3 if a.what == "db" else 1):
        got = []
        until(f"node {i + 1} does not read", 30, lambda: got.append(kept(i)))
        rows = got[0]
        lost, twice = acked - set(rows), len(rows) - len(set(rows))
        print(f"node {i + 1}: {len(acked)} acknowledged, {len(rows)} there, {len(lost)} lost, {twice} twice", flush=True)
        bad = bad or bool(lost or twice)
    if not bad:
        break
    # Told apart: gone for good, or only not read this time.
    time.sleep(5)
if bad:
    print(f"FAIL; logs in {root}")
    finish(1)
print("PASS")
finish(0)
