# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""A cluster whose nodes are restarted, or replaced, while clients write.

    python3 rolling.py restart DOVY_DB [--rounds N] [--kill] [--pause S]
    python3 rolling.py replace DOVY_DB [--kill] [--pause S]

`restart` stops each node (SIGTERM, or SIGKILL with --kill) and starts it
again, one after the other, going on as soon as it serves. `replace` adds a
node with a new id and an empty directory, then stops an old one for good,
until none of the first three is left; --pause is how long it waits after
each stop, and the copies must be made again in that time. Writers insert
rows and move money between accounts; a statement refused is tried again.
At the end no acknowledged row may be missing or doubled, the total of the
accounts must be unchanged, and every node must serve.

DUMPDB, when set, names a program that prints a stopped database's keys and
checksums: the nodes' copies are then compared too.
"""
import argparse, collections, os, random, shutil, signal, socket, subprocess, tempfile, threading, time
import psycopg

ap = argparse.ArgumentParser()
ap.add_argument("what", choices=["restart", "replace"])
ap.add_argument("binary")
ap.add_argument("--rounds", type=int, default=2)
ap.add_argument("--kill", action="store_true")
ap.add_argument("--pause", type=float, default=0)
ap.add_argument("--rows", type=int, default=5000, help="rows of 500 bytes before the first stop")
ap.add_argument("--seed", type=int, default=1)
a = ap.parse_args()
random.seed(a.seed)
root = tempfile.mkdtemp(prefix="rolling-")
stop, lock = threading.Event(), threading.Lock()
acked, unknown, errors, problems, last = set(), 0, collections.Counter(), [], [time.time(), 0.0]
began = time.time()


def port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class Node:
    def __init__(self, id, join=False):
        self.id, self.join, self.pg, self.inner, self.up = id, join, port(), port(), False

    def start(self):
        others = [n for n in nodes if n is not self and n.up]
        cmd = [a.binary, "--data", f"{root}/{self.id}", "--listen", f"127.0.0.1:{self.pg}", "--node-id", str(self.id),
               "--cluster", f"127.0.0.1:{self.inner}", "--nodes", "3", "--lost-after", "5"]
        cmd += ["--seeds", ",".join(f"127.0.0.1:{n.inner}" for n in others)] if others else []
        cmd += ["--join"] if self.join else []
        self.p = subprocess.Popen(cmd, stdout=open(f"{root}/{self.id}.log", "a"), stderr=subprocess.STDOUT)
        self.up = True

    def connect(self):
        return psycopg.connect(host="127.0.0.1", port=self.pg, user="dovy", dbname="dovy", autocommit=True, connect_timeout=5)

    def end(self):
        self.up = False
        self.p.send_signal(signal.SIGKILL if a.kill else signal.SIGTERM)
        t = time.time()
        try:
            self.p.wait(40)
        except subprocess.TimeoutExpired:
            problems.append(f"node {self.id} did not stop in 40 s")
            self.p.kill()
            self.p.wait()
        return time.time() - t

    def serves(self, limit=60):
        t = time.time()
        while True:
            try:
                with self.connect() as c:
                    c.execute("set statement_timeout = '5s'")
                    c.execute("insert into probes values (%s, 0) on conflict (n) do update set v = probes.v + 1", (self.id,))
                return time.time() - t
            except psycopg.Error as e:
                if time.time() - t > limit:
                    problems.append(f"node {self.id} does not serve after {limit} s: {str(e).strip()[:150]}")
                    return limit
                time.sleep(0.1)


def say(text):
    print(f"{time.time() - began:6.1f} {text}", flush=True)


def wrote(row):
    with lock:
        now = time.time()
        acked.add(row)
        last[1] = max(last[1], now - last[0])
        last[0] = now


def client(k):
    n, c = 0, None
    while not stop.is_set():
        try:
            if c is None:
                c = random.choice([x for x in nodes if x.up]).connect()
                c.execute("set statement_timeout = '10s'")
            n += 1
            if k % 2:
                c.execute("insert into rows values (%s, %s)", (f"{k}-{n}", "x" * 500))
                wrote(f"{k}-{n}")
            else:
                x, y = random.sample(range(40), 2)
                with c.transaction():
                    c.execute("update accounts set v = v - 1 where n = %s", (x,))
                    c.execute("update accounts set v = v + 1 where n = %s", (y,))
                    c.execute("insert into rows values (%s, '')", (f"{k}-{n}",))
                wrote(f"{k}-{n}")
        except psycopg.Error as e:
            with lock:
                errors[e.sqlstate or "connection lost"] += 1
            if e.sqlstate not in ("40001", "40P01"):
                if c is not None:
                    c.close()
                c = None
                time.sleep(0.02)


nodes = []
for i in (1, 2, 3):
    nodes.append(Node(i))
    nodes[-1].start()
    time.sleep(1)
for _ in range(100):
    try:
        with nodes[0].connect() as c:
            c.execute("create table if not exists rows (id text primary key, v text)")
            c.execute("create table if not exists accounts (n int primary key, v int)")
            c.execute("create table if not exists probes (n int primary key, v int)")
            c.execute("insert into accounts values " + ",".join(f"({g}, 1000)" for g in range(40)) + " on conflict do nothing")
            for at in range(0, a.rows, 500):
                c.execute("insert into rows values " + ",".join(f"('first-{g}', '{'x' * 500}')" for g in range(at, at + 500)) + " on conflict do nothing")
        break
    except psycopg.Error as e:
        failed = e
        time.sleep(0.3)
else:
    raise SystemExit(f"no cluster: {failed}; logs in {root}")
acked |= {f"first-{g}" for g in range(a.rows)}
threads = [threading.Thread(target=client, args=(k,), daemon=True) for k in range(6)]
last[0] = time.time()
for t in threads:
    t.start()
time.sleep(4)
say(f"{len(acked)} rows; longest wait for a write so far {last[1]:.1f} s")


def step(text):
    say(f"{text}; {len(acked)} rows, longest wait for a write {last[1]:.1f} s")
    last[1] = 0


last[1] = 0
if a.what == "restart":
    for _ in range(a.rounds):
        for n in nodes:
            took = n.end()
            n.start()
            back = n.serves()
            time.sleep(a.pause)
            step(f"node {n.id} restarted: stopped in {took:.1f} s, serves after {back:.1f} s")
else:
    for old in list(nodes):
        new = Node(old.id + 3, join=True)
        nodes.append(new)
        new.up = False
        new.start()
        back = new.serves()
        took = old.end()
        nodes.remove(old)
        time.sleep(a.pause)
        step(f"node {new.id} in place of {old.id}: serves after {back:.1f} s, the old one stopped in {took:.1f} s")
for n in nodes:
    n.serves(20)
time.sleep(2)
stop.set()
for t in threads:
    t.join(20)
for n in nodes:
    try:
        with n.connect() as c:
            rows = [r[0] for r in c.execute("select id from rows")]
            total = c.execute("select sum(v) from accounts").fetchone()[0]
        lost = acked - set(rows)
        if lost or len(rows) != len(set(rows)) or total != 40000:
            problems.append(f"node {n.id}: {len(lost)} rows lost, {len(rows) - len(set(rows))} doubled, total {total}")
    except psycopg.Error as e:
        problems.append(f"node {n.id} does not read: {str(e).strip()[:150]}")
say(f"{len(acked)} rows acknowledged; refused: {dict(errors)}")
time.sleep(5)
for n in nodes:
    n.p.kill()
    n.p.wait()
if os.environ.get("DUMPDB"):
    kept = []
    for n in nodes:
        copy = f"{root}/copy-{n.id}"
        shutil.copytree(f"{root}/{n.id}", copy, ignore=shutil.ignore_patterns("LOCK"))
        out = subprocess.run([os.environ["DUMPDB"], copy], capture_output=True, text=True).stdout
        kept.append({k: v for k, v in (l.split(" ", 1) for l in out.splitlines()) if k.startswith("552f")})
    every = set().union(*kept)
    for n, k in zip(nodes, kept):
        differ = sum(1 for x in k for y in kept if x in y and y[x] != k[x])
        say(f"the files of node {n.id}: {len(k)} of {len(every)} keys, {differ} different")
        if len(k) != len(every) or differ:
            problems.append(f"the copy of node {n.id} is not whole")
print("FAIL: " + "; ".join(problems) + f"; logs in {root}" if problems else "PASS")
if not problems:
    shutil.rmtree(root)
os._exit(1 if problems else 0)
