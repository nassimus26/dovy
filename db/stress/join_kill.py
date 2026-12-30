# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Transactions of Dovy-DB with a part in PostgreSQL, every side killed.

    python3 join_kill.py DOVY_DB DOVY_JOIN_POSTGRES PG_BIN [--rounds N] [--seed N]

Clients write a row in Dovy-DB and one in PostgreSQL under the same id:
half give the work to Dovy-DB, half prepare it on their own connection.
Some transactions are refused by a check in PostgreSQL. Each round kills
the database, the adapter or PostgreSQL with SIGKILL.

With --stream DOVY_BROKER DOVY_JOIN_BROKER, each transaction also sends a
message to a Dovy-Broker node, which is killed too.

At the end all must have the same rows, once each, all those acknowledged, none
of those refused, and nothing may be left prepared.

Needs psycopg and a PostgreSQL of version 12 or later; as root, the user
`postgres` runs it.
"""
import argparse, collections, os, random, re, shutil, signal, socket, subprocess, sys, tempfile, threading, time
import psycopg

ap = argparse.ArgumentParser()
ap.add_argument("db")
ap.add_argument("adapter")
ap.add_argument("pg")
ap.add_argument("--rounds", type=int, default=6)
ap.add_argument("--seed", type=int, default=1)
ap.add_argument("--stream", nargs=2, metavar=("DOVY_BROKER", "DOVY_JOIN_BROKER"))
ap.add_argument("--clients", type=int, default=6)
a = ap.parse_args()
rng = random.Random(a.seed)
root = tempfile.mkdtemp(prefix="join-kill-")
os.chmod(root, 0o755)
SECRET = "a secret for the kill test"


def port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


dp, ap_, pp, sp, sa = (port() for _ in range(5))
as_pg = {"user": "postgres"} if os.getuid() == 0 else {}
os.mkdir(f"{root}/pg")
if as_pg:
    shutil.chown(f"{root}/pg", "postgres")
subprocess.run([f"{a.pg}/initdb", "-D", f"{root}/pg", "-A", "trust", "-U", "postgres"], check=True, stdout=subprocess.DEVNULL, cwd="/", **as_pg)
open(f"{root}/secret", "w").write(SECRET)


class Proc:
    def __init__(self, name, cmd, **more):
        self.name, self.cmd, self.more, self.p = name, cmd, more, None

    def start(self):
        self.p = subprocess.Popen(self.cmd, stdout=open(f"{root}/{self.name}.log", "a"), stderr=subprocess.STDOUT, start_new_session=True, cwd="/", **self.more)

    def kill(self):
        try:
            os.killpg(self.p.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        self.p.wait()


pg = Proc("postgres", [f"{a.pg}/postgres", "-D", f"{root}/pg", "-p", str(pp), "-k", "/tmp", "-c", "max_prepared_transactions=200", "-c", "max_connections=200"], **as_pg)
db = Proc("db", [a.db, "--data", f"{root}/d", "--listen", f"127.0.0.1:{dp}"])
adapter = Proc("adapter", [a.adapter, "--database", f"postgres://postgres@127.0.0.1:{pp}/postgres", "--secret-file", f"{root}/secret", "--listen", f"127.0.0.1:{ap_}", "--work"])
procs = [db, adapter, pg]
if a.stream:
    from confluent_kafka import Consumer, TopicPartition
    from confluent_kafka.admin import AdminClient, NewTopic

    node = Proc("stream", [a.stream[0], "--data", f"{root}/s", "--listen", f"127.0.0.1:{sp}", "--no-auto-create"])
    beside = Proc("stream-adapter", [a.stream[1], "--nodes", f"127.0.0.1:{sp}", "--secret-file", f"{root}/secret", "--listen", f"127.0.0.1:{sa}"])
    procs += [node, beside]


def messages():
    quiet = {"bootstrap.servers": f"127.0.0.1:{sp}", "group.id": "check", "log_level": 0}
    c = Consumer(quiet)
    out = []
    for p in range(3):
        end = c.get_watermark_offsets(TopicPartition("sold", p), timeout=10)[1]
        at = 0
        c.assign([TopicPartition("sold", p, 0)])
        last = time.time()
        while time.time() - last < 2:
            m = c.poll(0.2)
            if m is not None and not m.error():
                out.append(int(m.value()))
                last = time.time()
                if m.offset() >= end - 1:
                    break
    c.close()
    return out


def dovy(limit=2):
    return psycopg.connect(host="127.0.0.1", port=dp, user="dovy", dbname="dovy", connect_timeout=limit)


def postgres(limit=2):
    return psycopg.connect(host="127.0.0.1", port=pp, user="postgres", dbname="postgres", connect_timeout=limit)


def when(what, ask, limit=60):
    end = time.time() + limit
    while True:
        try:
            return ask()
        except (psycopg.Error, OSError):
            if time.time() > end:
                sys.exit(f"{what} does not answer: logs in {root}")
            time.sleep(0.1)


stop, lock = threading.Event(), threading.Lock()
acked, undone, doubt = set(), set(), set()
why = collections.Counter()


def client(n):
    r = random.Random(a.seed * 1000 + n)
    i, d, p = 0, None, None
    while not stop.is_set():
        i += 1
        x = n * 10_000_000 + i
        amount = -1 if r.random() < 0.1 else 1
        state = "none"
        try:
            if d is None or d.closed:
                d = dovy()
            if p is None or p.closed:
                p = postgres()
                p.autocommit = True
            d.execute("insert into orders values (%s)", (x,))
            if a.stream:
                d.execute("select * from join_transaction('stream', %s)", ('{"topic": "sold", "key": "%d", "value": "%d"}' % (x, x),))
            if r.random() < 0.5:
                d.execute("select * from join_transaction('pg', %s)", ('{"sql": "insert into sold values (?, ?)", "params": [%d, %d]}' % (x, amount),))
            else:
                name = d.execute("select * from join_transaction('pg')").fetchone()[0]
                p.execute("begin")
                p.execute("insert into sold values (%s, %s)", (x, amount))
                p.execute(f"prepare transaction '{name}'")
            if r.random() < 0.1:
                d.rollback()
                undone.add(x)
                continue
            state = "sent"
            d.commit()
            acked.add(x)
        except psycopg.Error as e:
            why[re.sub(r"\d+", "N", str(e).split("\n")[0])[:160]] += 1
            (doubt if state == "sent" and e.sqlstate is None else undone).add(x)
            for c in (d, p):
                try:
                    c and c.close()
                except Exception:
                    pass
            d = p = None
            time.sleep(0.02)


failed = []
try:
    for s in (pg, db):
        s.start()
    when("PostgreSQL", lambda: postgres().execute("create table sold (id bigint primary key, count int check (count > 0))").connection.commit())
    adapter.start()
    if a.stream:
        node.start()
        time.sleep(1)
        admin = AdminClient({"bootstrap.servers": f"127.0.0.1:{sp}"})
        for f in admin.create_topics([NewTopic("sold", 3, 1)]).values():
            f.result()
        beside.start()
    c = when("Dovy-DB", dovy)
    c.execute("create table orders (id bigint primary key)")
    c.execute(f"create participant pg with (url = 'http://127.0.0.1:{ap_}', secret = '{SECRET}')")
    if a.stream:
        c.execute(f"create participant stream with (url = 'http://127.0.0.1:{sa}', secret = '{SECRET}')")
    c.commit()
    c.close()
    threads = [threading.Thread(target=client, args=(n + 1,)) for n in range(a.clients)]
    for t in threads:
        t.start()
    for r in range(a.rounds):
        time.sleep(rng.uniform(1, 3))
        s = rng.choice(procs)
        print(f"round {r + 1}: {s.name}, {len(acked)} commits acknowledged", flush=True)
        s.kill()
        if s is pg:
            # Its children end with it, a moment later.
            time.sleep(1)
        time.sleep(rng.uniform(0, 2))
        s.start()
        if s not in (db, pg):
            time.sleep(0.5)
        # An adapter ends when its product is not there as it starts.
        for one in procs:
            if one.p.poll() is not None:
                one.start()
    time.sleep(3)
    stop.set()
    for t in threads:
        t.join()
    p = when("PostgreSQL", postgres)
    p.autocommit = True
    end = time.time() + 60
    while (left := p.execute("select gid, now() - prepared from pg_prepared_xacts").fetchall()) and time.time() < end:
        time.sleep(0.5)
    if left:
        failed.append(f"{len(left)} parts are left prepared: {left[:3]}")
    d = when("Dovy-DB", dovy)
    waiting = d.execute("select * from join_waiting()").fetchall()
    if waiting:
        failed.append(f"{len(waiting)} commits are not confirmed: {waiting[:3]}")
    here = {x for (x,) in d.execute("select id from orders").fetchall()}
    there = {x for (x,) in p.execute("select id from sold").fetchall()}
    if here != there:
        failed.append(f"{len(here - there)} rows only in Dovy-DB, {len(there - here)} only in PostgreSQL: {sorted(here ^ there)[:5]}")
    if a.stream:
        sent = messages()
        if len(sent) != len(set(sent)):
            failed.append(f"{len(sent) - len(set(sent))} messages twice")
        if set(sent) != here:
            failed.append(f"{len(here - set(sent))} rows without their message, {len(set(sent) - here)} messages without their row")
    if acked - here:
        failed.append(f"{len(acked - here)} acknowledged rows lost")
    if undone & here:
        failed.append(f"{len(undone & here)} rows of transactions that were undone")
    print(f"{len(here)} rows everywhere, {len(acked)} acknowledged, {len(doubt & here)} of {len(doubt)} in doubt kept, {len(undone)} undone")
    for text, n in why.most_common(5):
        print(f"  {n} times: {text}")
finally:
    stop.set()
    for s in procs:
        if s.p:
            s.kill()
for f in failed:
    print("FAIL:", f)
if failed:
    print("logs in", root)
    sys.exit(1)
shutil.rmtree(root)
print("PASS")
