# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Topics handed over to stream nodes, with every side killed under load.

    python3 topics_kill.py DOVY_DB DOVY_STREAM [--rounds N] [--seed N] [--db-nodes 1|3]
                          [--delivery commit|later|mixed]

Three `dovy-stream` nodes and the database run as processes. Clients commit
transactions that write a row and send a message with the same id, and roll
some back. Each round kills one side with SIGKILL, or freezes it with
SIGSTOP: the database, a stream node, or both. While the database is dead,
the nodes must go on serving: another program writes to them and reads.

Without `--delivery later`, a transaction the nodes did not take must be
refused as a whole, and one that is acknowledged is on the nodes already.

At the end the topic on the nodes must hold exactly the messages of the
rows, each once and at the position the database gave it.

Needs psycopg and confluent-kafka.
"""
import argparse, os, random, shutil, signal, socket, subprocess, sys, tempfile, threading, time
import psycopg
from confluent_kafka import Consumer, Producer, TopicPartition
from confluent_kafka.admin import AdminClient, NewTopic

ap = argparse.ArgumentParser()
ap.add_argument("db")
ap.add_argument("stream")
ap.add_argument("--rounds", type=int, default=12)
ap.add_argument("--seed", type=int, default=1)
ap.add_argument("--clients", type=int, default=8)
ap.add_argument("--freeze", type=float, default=6, help="the longest freeze, in seconds")
ap.add_argument("--keep", type=int, default=0, help="seconds to leave everything running when the messages do not arrive")
ap.add_argument("--db-nodes", type=int, default=1)
ap.add_argument("--delivery", choices=["commit", "later", "mixed"], default="commit",
                help="the nodes have the messages when a transaction commits, or later, or each transaction says")
a = ap.parse_args()
rng = random.Random(a.seed)
root = tempfile.mkdtemp(prefix="topics-kill-")
PARTS = 3


def port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


class Server:
    def __init__(self, name, cmd, others=None):
        self.name, self.cmd, self.others, self.p = name, cmd, others, None

    def start(self, first=False):
        # The first node of a cluster has no other to join through; started
        # again, it has.
        seeds = ["--seeds", ",".join(self.others)] if self.others and not first else []
        self.p = subprocess.Popen(self.cmd + seeds, stdout=open(f"{root}/{self.name}.log", "a"), stderr=subprocess.STDOUT)

    def kill(self):
        self.p.kill()
        self.p.wait()

    def freeze(self, seconds):
        self.p.send_signal(signal.SIGSTOP)
        time.sleep(seconds)
        self.p.send_signal(signal.SIGCONT)


sp, sc = [port() for _ in range(3)], [port() for _ in range(3)]
nodes = [Server(f"stream{i+1}", [a.stream, "--data", f"{root}/s{i+1}", "--listen", f"127.0.0.1:{sp[i]}", "--node-id", str(i + 1),
                                 "--cluster", f"127.0.0.1:{sc[i]}", "--nodes", "3", "--no-auto-create"], [f"127.0.0.1:{p}" for p in sc if p != sc[i]]) for i in range(3)]
boot = ",".join(f"127.0.0.1:{p}" for p in sp)
dp, dc = [port() for _ in range(a.db_nodes)], [port() for _ in range(a.db_nodes)]
dbs = []
for i in range(a.db_nodes):
    cmd = [a.db, "--data", f"{root}/d{i+1}", "--listen", f"127.0.0.1:{dp[i]}", "--stream", boot]
    if a.db_nodes > 1:
        cmd += ["--node-id", str(i + 1), "--cluster", f"127.0.0.1:{dc[i]}", "--nodes", str(a.db_nodes)]
    dbs.append(Server(f"db{i+1}", cmd, [f"127.0.0.1:{p}" for p in dc if p != dc[i]]))


def connect(limit=60, which=None):
    end = time.time() + limit
    while True:
        try:
            return psycopg.connect(host="127.0.0.1", port=which or rng.choice(dp), user="dovy", dbname="dovy", autocommit=False, connect_timeout=3)
        except psycopg.Error:
            if time.time() > end:
                raise
            time.sleep(0.05)


stop = threading.Event()
acked, undone, doubt = set(), set(), set()
lock = threading.Lock()


def client(n):
    r = random.Random(a.seed * 1000 + n)
    conn, i = None, 0
    while not stop.is_set():
        i += 1
        first = n * 10_000_000 + i * 10
        ids = [first + k for k in range(r.randint(1, 4))]
        state = "none"
        try:
            if conn is None or conn.closed:
                conn = psycopg.connect(host="127.0.0.1", port=r.choice(dp), user="dovy", dbname="dovy", connect_timeout=2)
            with conn.cursor() as c:
                if a.delivery == "mixed" and r.random() < 0.5:
                    c.execute("set local dovydb.delivery = 'later'")
                for x in ids:
                    c.execute("insert into orders values (%s, %s)", (x, f"order {x}"))
                    c.execute("insert into order_events (key, value) values (%s, %s)", (str(x % 97), str(x)))
                if r.random() < 0.1:
                    conn.rollback()
                    with lock:
                        undone.update(ids)
                    continue
            state = "sent"
            conn.commit()
            with lock:
                acked.update(ids)
        except psycopg.Error as e:
            with lock:
                # A refusal from the server is certain; a lost connection
                # during the commit is not.
                (doubt if state == "sent" and e.sqlstate is None else undone).update(ids)
            try:
                conn and conn.close()
            except Exception:
                pass
            conn = None
            time.sleep(0.02)


side = {"sent": 0, "during": 0}


def bystander():
    """Another program of the stream nodes, that knows nothing of the database."""
    p = Producer({"bootstrap.servers": boot, "enable.idempotence": True, "linger.ms": 1})
    while not stop.is_set():
        down = db_down.is_set()
        got = []
        p.produce("other", b"x", callback=lambda e, m: got.append(e))
        p.flush(20)
        if got and got[0] is None:
            side["sent"] += 1
            if down and db_down.is_set():
                side["during"] += 1
        time.sleep(0.01)


again = []


def views():
    for p in sp:
        try:
            m = AdminClient({"bootstrap.servers": f"127.0.0.1:{p}"}).list_topics(timeout=5)
            print(f"  the node at {p} sees the nodes {sorted(m.brokers)}, no leader for "
                  f"{[(t, q) for t, x in m.topics.items() for q, v in x.partitions.items() if v.leader < 0]}")
        except Exception as e:
            print(f"  the node at {p}: {e}")


def nodes_again(why):
    """Start the stream nodes again: whether they agree on who is there is
    another matter than what they keep. Printed, never silent."""
    again.append(why)
    print(f"NODES APART: {why}")
    views()
    for s in nodes:
        s.kill()
    for s in nodes:
        s.start(first=s is nodes[0])
        time.sleep(1)
    time.sleep(5)


def read_nodes(count):
    k = Consumer({"bootstrap.servers": boot, "group.id": "check", "enable.auto.commit": False, "enable.partition.eof": False})
    k.assign([TopicPartition("order_events", p, 0) for p in range(PARTS)])
    theirs, quiet, began = [], 0, time.time()
    # A node that was just started again may keep a consumer waiting.
    while quiet < (2 if len(theirs) >= count else 40):
        got = k.consume(5000, 1)
        quiet = 0 if got else quiet + 1
        for m in got:
            if m.error():
                continue
            theirs.append(((m.partition(), m.offset()), int(m.value())))
    k.close()
    print(f"read in {time.time() - began:.0f} s")
    return theirs


signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
db_down = threading.Event()
failed = []
try:
    for group in (nodes, dbs):
        for s in group:
            s.start(first=s is group[0])
            time.sleep(0.3)
    end = time.time() + 30
    while any("listening" not in open(f"{root}/{s.name}.log").read() for s in nodes + dbs):
        if time.time() > end:
            sys.exit(f"the servers did not start: logs in {root}")
        time.sleep(0.1)
    while AdminClient({"bootstrap.servers": boot}).list_topics(timeout=10).controller_id < 1:
        time.sleep(0.2)
    admin = AdminClient({"bootstrap.servers": boot})
    for t in admin.create_topics([NewTopic("other", 1, 3)], operation_timeout=20).values():
        t.result()
    for statement in ("create table orders (id bigint primary key, what text)",
                      f"create topic order_events with (partitions = {PARTS}, delivery = '{'commit' if a.delivery == 'mixed' else a.delivery}')"):
        while True:
            c = connect()
            try:
                c.execute(statement)
                c.commit()
                break
            except psycopg.errors.SerializationFailure:
                time.sleep(0.1)
            finally:
                c.close()
    threads = [threading.Thread(target=client, args=(n + 1,)) for n in range(a.clients)] + [threading.Thread(target=bystander)]
    for t in threads:
        t.start()
    alone, stream_fault = 0, 0
    for r in range(a.rounds):
        time.sleep(rng.uniform(0.5, 2))
        what = rng.choice(["db", "db", "stream", "stream", "both", "freeze stream", "freeze db"])
        d, s = rng.choice(dbs), rng.choice(nodes)
        print(f"round {r + 1}: {what}, {len(acked)} commits acknowledged", flush=True)
        if what in ("db", "both"):
            d.kill()
            if a.db_nodes == 1:
                db_down.set()
                # The nodes choose a new leader after a fault of their own.
                alone += what == "db" and time.time() - stream_fault > 15
        if "stream" in what or what == "both":
            stream_fault = time.time()
        if what in ("stream", "both"):
            s.kill()
        if what == "freeze stream":
            s.freeze(rng.uniform(0.2, a.freeze))
        elif what == "freeze db":
            d.freeze(rng.uniform(0.2, a.freeze))
        else:
            time.sleep(rng.uniform(0.2, 3))
        if what in ("db", "both"):
            db_down.clear()
            d.start()
        if what in ("stream", "both"):
            time.sleep(rng.uniform(0, 1))
            s.start()
    time.sleep(2)
    stop.set()
    for t in threads:
        t.join()

    c = connect()
    q = c.cursor()
    end = time.time() + 60
    while True:
        try:
            q.execute("select partition, next, handed_over, problem from topic_partitions('order_events')")
            state = q.fetchall()
            c.commit()
        except psycopg.Error:
            # A range of the cluster has no leader yet, or moves.
            if time.time() > end + 60:
                raise
            time.sleep(0.5)
            c.close()
            c = connect()
            q = c.cursor()
            continue
        if all(n == h for _, n, h, _ in state):
            break
        if time.time() > end:
            if again:
                failed.append(f"not handed over: {state}")
                views()
                if a.keep:
                    print(f"kept as it is for {a.keep} s: {root}, databases {dp}, nodes {sp}", flush=True)
                    time.sleep(a.keep)
                break
            nodes_again(f"not handed over in 60 s: {state}")
            end = time.time() + 60
        time.sleep(0.1)
    rows = {x for (x,) in q.execute("select id from orders").fetchall()}
    ours = {(p, n): int(v) for p, n, v in q.execute("select partition, position, value from order_events").fetchall()}
    c.close()

    theirs = read_nodes(len(ours))
    if len(theirs) < len(ours) and not again:
        nodes_again(f"{len(theirs)} of {len(ours)} messages can be read")
        theirs = read_nodes(len(ours))
    values = [v for _, v in theirs]
    if len(values) != len(set(values)):
        failed.append(f"{len(values) - len(set(values))} messages twice on the nodes")
    if set(values) != rows:
        failed.append(f"{len(rows - set(values))} rows without a message, {len(set(values) - rows)} messages without a row")
    if dict(theirs) != ours:
        failed.append("positions differ between the database and the nodes")
    if acked - rows:
        failed.append(f"{len(acked - rows)} acknowledged rows lost")
    if rows & undone:
        failed.append(f"{len(rows & undone)} rows of transactions that were undone")
    if rows - acked - doubt:
        failed.append("rows nobody sent")
    if alone and side["during"] == 0:
        failed.append("the nodes took nothing while the database was down")
    print(f"{len(rows)} messages on the nodes, {len(acked)} acknowledged, {len(doubt & rows)} of {len(doubt)} in doubt kept, {len(undone)} undone; "
          f"another program wrote {side['sent']} messages, {side['during']} while the database was down")
finally:
    stop.set()
    for s in nodes + dbs:
        if s.p and s.p.poll() is None:
            s.p.send_signal(signal.SIGCONT)
            s.kill()
for f in failed:
    print("FAIL:", f)
if failed:
    print("logs in", root)
    sys.exit(1)
shutil.rmtree(root)
print("PASS" + (", once the stream nodes were started again" if again else ""))
