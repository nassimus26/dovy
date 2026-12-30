# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Transactions of Dovy-DB with parts in other products, under every fault.

    python3 join_chaos.py --bin DIR [--with pg,my,stream,stream2,py] [--db-nodes 1|3]
                          [--seconds N] [--seed N] [--faults kill,freeze,net,step,power,disk]

DIR holds dovy-db, dovy-broker, dovy-join-postgres, dovy-join-mysql and
dovy-join-broker. `py` is the example of db/join-kit/examples. Clients write
one row, under the same id, in Dovy-DB and in a random choice of the products,
and count it in one of five rows that all of them share. Some work breaks a
rule of its product, some transactions are rolled back.

Meanwhile, one fault after the other, drawn from the seed:

  kill    SIGKILL to a server, an adapter or a product, started again later
  freeze  SIGSTOP for some seconds
  net     the way from Dovy-DB to an adapter, or from an adapter to its
          product, is cut, slow, refuses, or loses the answers
  step    SIGKILL at one exact moment: before or after a call (prepare,
          finish) reaches a participant, on either side
  power   the computer of a server or a product goes off: every write it had
          not synced is lost (needs root, for a file system of its own)
  disk    its disk is full for some seconds (the same)

With `power` or `disk`, a step also does those at its moment.

At the end every product must have the same rows, once each, all those
acknowledged and none of those refused, the shared rows must count them, and
nothing may be left prepared or waiting.

Needs psycopg, pymysql and confluent-kafka, PostgreSQL 12 and MySQL 8.0.29 or
later.
"""
import argparse, asyncio, collections, fcntl, glob, hashlib, hmac, json, os, random, re, shutil, signal, socket, sqlite3, struct, subprocess, sys, tempfile, threading, time, urllib.request
import psycopg

ap = argparse.ArgumentParser()
ap.add_argument("--bin", required=True)
ap.add_argument("--with", dest="products", default="pg,my,stream,stream2,py")
ap.add_argument("--db-nodes", type=int, default=1)
ap.add_argument("--seconds", type=int, default=30)
ap.add_argument("--seed", type=int, default=1)
ap.add_argument("--clients", type=int, default=6)
ap.add_argument("--faults", default="kill,freeze,net,step")
ap.add_argument("--settle", type=int, default=100, help="seconds to get everything finished at the end")
ap.add_argument("--keep", action="store_true")
a = ap.parse_args()
rng = random.Random(a.seed)
kinds = a.faults.split(",")
products = a.products.split(",")
root = tempfile.mkdtemp(prefix="join-chaos-")
os.chmod(root, 0o755)
SECRET = "a secret for the chaos test"
HOT = 5
HERE = os.path.dirname(os.path.abspath(__file__))


# Below the ports the system gives to clients, so that a server that comes
# back finds its own still free.
given = []


def claimed():
    """A hundred ports that no run beside this one takes, while the file is open."""
    for n in range(200):
        f = open(f"{tempfile.gettempdir()}/join-chaos-ports-{n}", "w")
        try:
            fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return f, 11000 + n * 100
        except OSError:
            f.close()
    sys.exit("200 runs at once are too many")


claim, first_port = claimed()


def port():
    while True:
        p = first_port + len(given)
        given.append(p)
        with socket.socket() as s:
            try:
                s.bind(("127.0.0.1", p))
                return p
            except OSError:
                pass


class Proc:
    def __init__(self, name, cmd, pause=0.0, **more):
        self.name, self.cmd, self.pause, self.more, self.p = name, cmd, pause, more, None
        self.lock = threading.Lock()
        self.disk = None

    def start(self):
        with self.lock:
            if self.p is None or self.p.poll() is not None:
                self.p = subprocess.Popen(self.cmd, stdout=open(f"{root}/{self.name}.log", "a"), stderr=subprocess.STDOUT, start_new_session=True, cwd="/", **self.more)

    # To the program and what it started, PostgreSQL's sessions too.
    def signal(self, s):
        if self.p is None or self.p.poll() is not None:
            return
        ids = [self.p.pid]
        for i in ids:
            try:
                ids += [int(x) for t in os.listdir(f"/proc/{i}/task") for x in open(f"/proc/{i}/task/{t}/children").read().split()]
            except OSError:
                pass
        for i in ids:
            try:
                os.kill(i, s)
            except ProcessLookupError:
                pass

    def kill(self):
        self.signal(signal.SIGKILL)
        if self.p:
            self.p.wait()
        time.sleep(self.pause)


# A disk of its own for each server, which can fill up, and forget what was
# not synced.
disks = {}


class Disk:
    def __init__(self, name, mb):
        self.at, self.image = f"{root}/disk-{name}", f"{root}/{name}.img"
        os.mkdir(self.at)
        with open(self.image, "wb") as f:
            f.truncate(mb << 20)
        subprocess.run(["mkfs.ext4", "-q", "-m", "0", self.image], check=True)
        self.mount()

    def mount(self):
        subprocess.run(["mount", "-o", "loop", self.image, self.at], check=True)
        os.chmod(self.at, 0o755)

    def unmount(self):
        for _ in range(100):
            if subprocess.run(["umount", self.at], stderr=subprocess.DEVNULL).returncode == 0:
                return
            time.sleep(0.1)
        raise RuntimeError(f"{self.at} is still in use")

    # EXT4_IOC_SHUTDOWN without a flush of the journal: nothing reaches the
    # disk from here on.
    def off(self):
        d = os.open(self.at, os.O_RDONLY)
        fcntl.ioctl(d, 0x8004587D, struct.pack("I", 2))
        os.close(d)

    def fill(self):
        with open(f"{self.at}/filler", "ab") as f:
            for step in (16 << 20, 1 << 20, 4096):
                while True:
                    try:
                        os.posix_fallocate(f.fileno(), f.seek(0, 2), step)
                    except OSError:
                        break

    def empty(self):
        try:
            os.remove(f"{self.at}/filler")
        except FileNotFoundError:
            pass


# Where the server `name` keeps its files.
def home(name, mb):
    if "power" not in kinds and "disk" not in kinds:
        return f"{root}/{name}"
    disks[name] = Disk(name, mb)
    return f"{root}/disk-{name}/{name}"


def power(who):
    d = disks.get(who.disk)
    if d is None:
        return who.kill()
    who.signal(signal.SIGSTOP)
    d.off()
    who.kill()
    d.unmount()
    d.mount()


# A way between two programs that can be made to fail.
class Link:
    def __init__(self, name, to, http):
        self.name, self.to, self.http = name, to, http
        self.at = port()
        self.mode = "ok"
        self.trap = None
        self.open = set()

    async def serve(self):
        await asyncio.start_server(self.handle, "127.0.0.1", self.at)

    # `where` is "before" or "after" a call named `call`.
    def passes(self, where, data):
        t = self.trap
        if t and self.http and t[0] == where and (where == "after" or f"/{t[1]} ".encode() in data):
            self.trap = None
            return t[2]
        return None

    async def handle(self, r, w):
        if self.mode == "refuse":
            w.close()
            return
        try:
            r2, w2 = await asyncio.open_connection("127.0.0.1", self.to)
        except OSError:
            w.close()
            return
        state = {"call": b""}

        async def pump(src, dst, back):
            try:
                while data := await src.read(65536):
                    while self.mode == "cut":
                        await asyncio.sleep(0.05)
                    if self.mode == "slow":
                        await asyncio.sleep(random.uniform(0, 0.8))
                    if back and self.mode == "lose":
                        break
                    if not back:
                        state["call"] = data
                        act = self.passes("before", data)
                    else:
                        t = self.trap
                        act = self.passes("after", data) if t and f"/{t[1]} ".encode() in state["call"] else None
                    if act:
                        await asyncio.get_running_loop().run_in_executor(None, act)
                    dst.write(data)
                    await dst.drain()
            except (OSError, asyncio.CancelledError):
                pass
            finally:
                for x in (w, w2):
                    try:
                        x.close()
                    except Exception:
                        pass

        await asyncio.gather(pump(r, w2, False), pump(r2, w, True))


links = {}


def link(name, to, http=False):
    links[name] = Link(name, to, http)
    return links[name].at


open(f"{root}/secret", "w").write(SECRET)
procs, ways, held = {}, {}, {}


def beside(name, cmd, to):
    at = port()
    procs[name] = Proc(name, cmd + ["--secret-file", f"{root}/secret", "--listen", f"127.0.0.1:{at}"])
    ways[to] = link(f"db-{to}", at, True)


pg_bin = os.path.dirname(sorted(glob.glob("/usr/lib/postgresql/*/bin/initdb") or [shutil.which("initdb") or "/"])[-1])
if "pg" in products:
    pp = port()
    as_pg = {"user": "postgres"} if os.getuid() == 0 else {}
    pg_home = home("pg", 250)
    os.mkdir(pg_home)
    if as_pg:
        shutil.chown(pg_home, "postgres")
    subprocess.run([f"{pg_bin}/initdb", "-D", pg_home, "-A", "trust", "-U", "postgres", "--wal-segsize=1"], check=True, stdout=subprocess.DEVNULL, cwd="/", **as_pg)
    # Its children end with it, a moment later.
    procs["postgres"] = Proc("postgres", [f"{pg_bin}/postgres", "-D", pg_home, "-p", str(pp), "-k", "/tmp", "-c", "max_prepared_transactions=1000", "-c", "max_connections=200", "-c", f"fsync={'on' if disks else 'off'}", "-c", "min_wal_size=2MB", "-c", "max_wal_size=8MB", "-c", "wal_recycle=off"], pause=1, **as_pg)
    beside("pg-adapter", [f"{a.bin}/dovy-join-postgres", "--database", f"postgres://postgres@127.0.0.1:{link('adapter-pg', pp)}/postgres", "--work"], "pg")
if "my" in products:
    import pymysql

    mp = port()
    me = ["--user=root"] if os.getuid() == 0 else []
    my_home = home("my", 450)
    os.mkdir(my_home)
    subprocess.run(["mysqld", "--no-defaults", "--initialize-insecure", f"--datadir={my_home}/data", f"--log-error={root}/my-init.log"] + me, check=True)
    procs["mysql"] = Proc("mysql", ["mysqld", "--no-defaults", f"--datadir={my_home}/data", f"--port={mp}", "--bind-address=127.0.0.1", f"--socket={my_home}/s", "--mysqlx=0", "--secure-file-priv=NULL", f"--pid-file={my_home}/pid", f"--innodb-flush-log-at-trx-commit={1 if disks else 2}", "--innodb-redo-log-capacity=8M", "--skip-log-bin", "--max-connections=200"] + me)
    beside("my-adapter", [f"{a.bin}/dovy-join-mysql", "--database", f"mysql://root@127.0.0.1:{link('adapter-my', mp)}/shop?ssl-mode=disabled", "--work"], "my")
if "stream" in products:
    from confluent_kafka import Consumer, TopicPartition
    from confluent_kafka.admin import AdminClient, NewTopic

    sp = port()
    procs["stream"] = Proc("stream", [f"{a.bin}/dovy-broker", "--data", home("s", 250), "--listen", f"127.0.0.1:{sp}", "--no-auto-create"])
    beside("stream-adapter", [f"{a.bin}/dovy-join-broker", "--nodes", f"127.0.0.1:{sp}"], "stream")
    # A second adapter before the same topic, for messages of its own.
    if "stream2" in products:
        beside("stream2-adapter", [f"{a.bin}/dovy-join-broker", "--nodes", f"127.0.0.1:{sp}"], "stream2")
if "py" in products:
    wh = home("wh", 60) if len(disks) else f"{root}/wh"
    os.mkdir(wh)
    wh += "/wh.db"
    beside("warehouse", [sys.executable, f"{HERE}/../join-kit/examples/warehouse.py", "--data", wh], "py")

dp, dc = [port() for _ in range(a.db_nodes)], [port() for _ in range(a.db_nodes)]
dbs = []
for i in range(a.db_nodes):
    cmd = [f"{a.bin}/dovy-db", "--data", home(f"d{i + 1}", 300), "--listen", f"127.0.0.1:{dp[i]}"]
    if a.db_nodes > 1:
        cmd += ["--node-id", str(i + 1), "--cluster", f"127.0.0.1:{dc[i]}", "--nodes", str(a.db_nodes)]
        cmd += ["--seeds", ",".join(f"127.0.0.1:{dc[j]}" for j in range(a.db_nodes) if j != i)] if i else []
    dbs.append(Proc(f"db{i + 1}", cmd))
for i, d in enumerate(dbs):
    procs[d.name] = d
    d.disk = f"d{i + 1}"
for name, disk in (("postgres", "pg"), ("mysql", "my"), ("stream", "s"), ("warehouse", "wh")):
    if name in procs:
        procs[name].disk = disk


def start_all():
    async def run():
        for l in links.values():
            await l.serve()
        while True:
            await asyncio.sleep(3600)

    threading.Thread(target=lambda: asyncio.run(run()), daemon=True).start()


def dovy(i=None):
    p = dp[i] if i is not None else random.choice(dp)
    c = psycopg.connect(host="127.0.0.1", port=p, user="dovy", dbname="dovy", connect_timeout=3)
    return c


def postgres():
    return psycopg.connect(host="127.0.0.1", port=pp, user="postgres", dbname="postgres", connect_timeout=3, autocommit=True)


def mysql(db="shop"):
    return pymysql.connect(host="127.0.0.1", port=mp, user="root", database=db, connect_timeout=3, read_timeout=8, autocommit=True)


def rows(sql, ask):
    c = ask()
    try:
        cur = c.cursor()
        cur.execute(sql)
        return cur.fetchall() if cur.description else []
    finally:
        c.close()


# What the servers of Dovy-DB do now, for one that hangs.
def stacks():
    if shutil.which("gdb"):
        for q in dbs:
            with open(f"{root}/{q.name}.stacks", "w") as out:
                subprocess.run(["gdb", "-p", str(q.p.pid), "-batch", "-ex", "thread apply all bt 40"], stdout=out, stderr=subprocess.DEVNULL)


failed = []


def when(what, ask, limit=90):
    end = time.time() + limit
    while True:
        try:
            return ask()
        except Exception as e:
            if time.time() > end:
                stacks()
                failed.append(f"{what} does not answer: {str(e)[:200]}")
                raise SystemExit(f"FAIL: {what} does not answer: {str(e)[:200]}; logs in {root}")
            time.sleep(0.2)
            # A server that found its port taken, for one.
            for q in procs.values():
                if q.p is not None:
                    q.start()


stop = threading.Event()
acked, undone, doubt, parts = set(), set(), set(), {}
why, took, faults = collections.Counter(), [], collections.Counter()


def client(n):
    r = random.Random(a.seed * 1000 + n)
    i, d, p, m = 0, None, None, None
    while not stop.is_set():
        i += 1
        x = n * 10_000_000 + i
        hot = r.randrange(HOT)
        bad = r.random() < 0.05
        chosen = [q for q in products if r.random() < 0.7] or [r.choice(products)]
        parts[x] = (hot, chosen)
        state = "none"
        began = time.time()
        try:
            if d is None or d.closed:
                d = dovy()
            d.execute("insert into orders values (%s, %s, %s)", (x, hot, " ".join(chosen)))
            if r.random() < 0.3:
                d.execute("select id from orders where id = %s", (x - 1,)).fetchall()
            for q in chosen:
                if q == "pg":
                    if r.random() < 0.7:
                        for w in ({"sql": "insert into sold values (?, ?)", "params": [x, 0 if bad else 1]}, {"sql": "update hot set n = n + 1 where id = ?", "params": [hot]}):
                            d.execute("select * from join_transaction('pg', %s)", (json.dumps(w),))
                    else:
                        if p is None or p.closed:
                            p = postgres()
                        name = d.execute("select * from join_transaction('pg')").fetchone()[0]
                        p.execute("begin")
                        p.execute("set local lock_timeout = '3s'")
                        p.execute("insert into sold values (%s, %s)", (x, 0 if bad else 1))
                        p.execute("update hot set n = n + 1 where id = %s", (hot,))
                        p.execute(f"prepare transaction '{name}'")
                elif q == "my":
                    if r.random() < 0.7:
                        for w in ({"sql": "insert into sold values (?, ?)", "params": [x, 0 if bad else 1]}, {"sql": "update hot set n = n + 1 where id = ?", "params": [hot]}):
                            d.execute("select * from join_transaction('my', %s)", (json.dumps(w),))
                    else:
                        if m is None or not m.open:
                            m = mysql()
                        name = d.execute("select * from join_transaction('my')").fetchone()[0]
                        k = m.cursor()
                        k.execute("set innodb_lock_wait_timeout = 3")
                        k.execute(f"xa start '{name}'")
                        k.execute("insert into sold values (%s, %s)", (x, 0 if bad else 1))
                        k.execute("update hot set n = n + 1 where id = %s", (hot,))
                        k.execute(f"xa end '{name}'")
                        k.execute(f"xa prepare '{name}'")
                elif q in ("stream", "stream2"):
                    d.execute("select * from join_transaction(%s, %s)", (q, json.dumps({"topic": "sold", "key": str(hot), "value": str(x if q == "stream" else -x)})))
                else:
                    d.execute("select * from join_transaction(%s, %s)", ("late" if hot == 0 else "py", json.dumps({"sku": hot + 1, "count": 1, "id": x})))
            if r.random() < 0.05:
                d.rollback()
                undone.add(x)
                continue
            state = "sent"
            d.commit()
            acked.add(x)
            took.append(time.time() - began)
        except Exception as e:
            code = getattr(e, "sqlstate", None)
            sure = state == "none" or code is not None and not code.startswith("08")
            (undone if sure else doubt).add(x)
            why[("" if sure else "UNKNOWN ") + re.sub(r"\d+", "N", str(e).split("\n")[0])[:170]] += 1
            for c in (d, p, m):
                try:
                    c and c.close()
                except Exception:
                    pass
            d = p = m = None
            time.sleep(0.02)


def revive():
    for q in procs.values():
        q.start()


def fault():
    kind = rng.choice(kinds)
    who = rng.choice(list(procs.values()))
    away = rng.uniform(0.2, 2.5)
    if kind == "kill":
        faults[f"kill {who.name}"] += 1
        who.kill()
        time.sleep(away)
    elif kind == "freeze":
        away = rng.uniform(0.5, 8)
        faults[f"freeze {who.name}"] += 1
        who.signal(signal.SIGSTOP)
        time.sleep(away)
        who.signal(signal.SIGCONT)
    elif kind == "power":
        faults[f"power {who.name}"] += 1
        power(who)
        time.sleep(away)
    elif kind == "disk":
        name = rng.choice(list(disks))
        faults[f"disk {name}"] += 1
        disks[name].fill()
        time.sleep(rng.uniform(1, 8))
        disks[name].empty()
    elif kind == "net":
        l = rng.choice(list(links.values()))
        mode = rng.choice(["cut", "slow", "refuse", "lose"])
        faults[f"{mode} {l.name}"] += 1
        l.mode = mode
        # Now and then for longer than the 30 s after which Dovy-DB asks for
        # what was left.
        time.sleep(rng.uniform(32, 40) if a.seconds >= 60 and rng.random() < 0.3 else rng.uniform(0.5, 7))
        l.mode = "ok"
    else:
        to = rng.choice([l for l in links.values() if l.http])
        name = to.name[3:]
        sides = dbs + [q for q in procs.values() if q.name in (f"{name}-adapter", {"pg": "postgres", "my": "mysql", "stream": "stream", "stream2": "stream", "py": "warehouse"}[name])]
        victim = rng.choice(sides)
        where, call = rng.choice(["before", "after"]), rng.choice(["prepare", "finish"])
        done = threading.Event()
        how = rng.choice(["kill"] + [k for k in ("power", "disk") if k in kinds and victim.disk in disks])

        def act():
            if how == "disk":
                disks[victim.disk].fill()
            elif how == "power":
                power(victim)
            else:
                victim.kill()
            done.set()

        to.trap = (where, call, act)
        if done.wait(5):
            faults[f"step {where} {call} at {name}: {how} {re.sub(r'[0-9]', '', victim.name)}"] += 1
        to.trap = None
        time.sleep(away)
        if how == "disk":
            time.sleep(3)
            disks[victim.disk].empty()
    revive()


def sent():
    c = Consumer({"bootstrap.servers": f"127.0.0.1:{sp}", "group.id": "check", "log_level": 0})
    out = []
    try:
        for p in range(3):
            end = c.get_watermark_offsets(TopicPartition("sold", p), timeout=10)[1]
            c.assign([TopicPartition("sold", p, 0)])
            last = time.time()
            while time.time() - last < 3:
                m = c.poll(0.2)
                if m is not None and not m.error():
                    out.append(int(m.value()))
                    last = time.time()
                    if m.offset() >= end - 1:
                        break
    finally:
        c.close()
    return out


def held():
    at = int(procs["stream-adapter"].cmd[-1].split(":")[1])
    body = json.dumps({"database": "any"}).encode()
    t = str(int(time.time()))
    sign = hmac.new(SECRET.encode(), f"{t}\n/dovy-join/v1/list\n".encode() + body, hashlib.sha256).hexdigest()
    q = urllib.request.Request(f"http://127.0.0.1:{at}/dovy-join/v1/list", body, {"Dovy-Join-Signature": f"t={t},v1={sign}"})
    with urllib.request.urlopen(q, timeout=8) as r:
        return [x["transaction"] for x in json.load(r)["transactions"]]


def left():
    out = []
    if "stream" in products:
        out += [("stream", x) for x in held()]
    if "pg" in products:
        out += [("postgres", x[0]) for x in rows("select gid from pg_prepared_xacts", postgres)]
    if "my" in products:
        out += [("mysql", x[3]) for x in rows("xa recover", mysql)]
    if "py" in products:
        w = sqlite3.connect(wh, timeout=5)
        out += [("warehouse", x) for (x,) in w.execute("select id from parts where state = 'prepared'")]
        w.close()
    out += [("waiting", *x) for x in rows("select * from join_waiting()", dovy)]
    return out


began = time.time()
try:
    start_all()
    for q in procs.values():
        if "adapter" not in q.name:
            q.start()
            if q in dbs and a.db_nodes > 1:
                time.sleep(1.5)
    if "pg" in products:
        when("PostgreSQL", postgres).close()
        c = postgres()
        c.execute("create table sold (id bigint primary key, count int check (count > 0)); create table hot (id int primary key, n bigint not null)")
        c.execute(f"insert into hot select g, 0 from generate_series(0, {HOT - 1}) g")
        c.close()
    if "my" in products:
        when("MySQL", lambda: mysql(None)).close()
        rows("create database shop", lambda: mysql(None))
        rows("create table sold (id bigint primary key, count int check (count > 0))", mysql)
        rows("create table hot (id int primary key, n bigint not null)", mysql)
        rows("insert into hot values " + ", ".join(f"({i}, 0)" for i in range(HOT)), mysql)
    if "py" in products:
        time.sleep(1)
        w = sqlite3.connect(wh, timeout=5)
        w.execute("update stock set count = 1000000000")
        w.commit()
        w.close()
    if "stream" in products:
        time.sleep(1)
        admin = AdminClient({"bootstrap.servers": f"127.0.0.1:{sp}", "log_level": 0})
        for f in admin.create_topics([NewTopic("sold", 3, 1)]).values():
            f.result()
    revive()

    def tables():
        c = dovy(0)
        c.autocommit = True
        have = {x for (x,) in c.execute("select name from join_participants()").fetchall()}
        if "orders" not in have:
            try:
                c.execute("create table orders (id bigint primary key, hot int, parts text)")
            except psycopg.errors.DuplicateTable:
                pass
        for name, at in ways.items():
            for as_, more in ((name, ""),) + ((("late", ", delivery = 'later'"),) if name == "py" else ()):
                if as_ not in have:
                    c.execute(f"create participant {as_} with (url = 'http://127.0.0.1:{at}', secret = '{SECRET}'{more})")
        c.close()

    when("Dovy-DB", tables)
    threads = [threading.Thread(target=client, args=(n + 1,), daemon=True) for n in range(a.clients)]
    for t in threads:
        t.start()
    time.sleep(1)
    end = time.time() + a.seconds
    while time.time() < end and a.faults != "none":
        fault()
        time.sleep(rng.uniform(0.2, 1.5))
    time.sleep(max(0, end - time.time()))
    time.sleep(3)
    revive()
    stop.set()
    for t in threads:
        t.join(60)
        if t.is_alive():
            failed.append("a client still waits after 60 s")
    began_settling = time.time()
    rest = [("?",)]
    course = []
    while rest and time.time() - began_settling < a.settle:
        # A trap that closed late may have filled one after it was emptied.
        for d in disks.values():
            d.empty()
        revive()
        try:
            rest = left()
        except Exception as e:
            rest = [("no answer", str(e)[:200])]
        now = dict(collections.Counter(x[0] if x[0] != "no answer" else " ".join(x) for x in rest))
        if not course or course[-1][1] != now:
            course.append((round(time.time() - began_settling, 1), now))
        time.sleep(0.3)
    settled = time.time() - began_settling
    if rest:
        stacks()
        failed.append(f"{len(rest)} parts are left after {a.settle} s: {rest[:4]}")
    here = {x: (h, set(ps.split())) for x, h, ps in when("Dovy-DB", lambda: rows("select id, hot, parts from orders", dovy))}
    there = {}
    if "pg" in products:
        there["pg"] = [x for (x,) in rows("select id from sold", postgres)]
        hot = dict(rows("select id, n from hot", postgres))
        want = collections.Counter(h for h, ps in here.values() if "pg" in ps)
        if any(hot[k] != want[k] for k in range(HOT)):
            failed.append(f"the shared rows of PostgreSQL count {hot}, not {dict(want)}")
    if "my" in products:
        there["my"] = [x for (x,) in rows("select id from sold", mysql)]
        hot = dict(rows("select id, n from hot", mysql))
        want = collections.Counter(h for h, ps in here.values() if "my" in ps)
        if any(hot[k] != want[k] for k in range(HOT)):
            failed.append(f"the shared rows of MySQL count {hot}, not {dict(want)}")
    if "stream" in products:
        messages = when("Dovy-Broker", sent)
        there["stream"] = [x for x in messages if x > 0]
        if "stream2" in products:
            there["stream2"] = [-x for x in messages if x < 0]
    if "py" in products:
        w = sqlite3.connect(wh, timeout=5)
        there["py"] = [one["id"] for (work,) in w.execute("select work from parts where state = 'committed'") for one in json.loads(work)]
        bad = w.execute("select count(*) from stock where reserved <> 0").fetchone()[0]
        gone = w.execute("select sum(1000000000 - count) from stock").fetchone()[0]
        if bad or gone != len(there["py"]):
            failed.append(f"the warehouse has {bad} articles still reserved, and gave {gone} for {len(there['py'])} rows")
        w.close()
    for name, have in there.items():
        want = {x for x, (h, ps) in here.items() if name in ps}
        if len(have) != len(set(have)):
            failed.append(f"{len(have) - len(set(have))} rows twice in {name}")
        if set(have) != want:
            failed.append(f"{name}: {len(want - set(have))} rows are missing, {len(set(have) - want)} should not be there: {sorted(want ^ set(have))[:5]}")
    if acked - set(here):
        failed.append(f"{len(acked - set(here))} acknowledged rows lost: {sorted(acked - set(here))[:5]}")
    if undone & set(here):
        failed.append(f"{len(undone & set(here))} rows of transactions that were undone: {sorted(undone & set(here))[:5]}")
    took.sort()
    slow = took[int(len(took) * 0.99)] if took else 0
    print(json.dumps({"seed": a.seed, "with": a.products, "db_nodes": a.db_nodes, "ok": not failed, "rows": len(here), "acked": len(acked), "undone": len(undone), "doubt": len(doubt), "doubt_kept": len(doubt & set(here)), "settled_s": round(settled, 1), "p50_ms": round(took[len(took) // 2] * 1000) if took else 0, "p99_ms": round(slow * 1000), "faults": dict(faults)}))
    if settled > 10:
        print("  left while settling:", course)
    if a.keep or failed:
        for text, n in why.most_common(8):
            print(f"  {n} times: {text}")
finally:
    stop.set()
    for q in procs.values():
        q.signal(signal.SIGCONT)
        q.kill()
    for d in disks.values():
        d.empty()
        if not failed:
            d.unmount()
for f in failed:
    print("FAIL:", f)
if failed:
    print("logs in", root)
    os._exit(1)
if not a.keep:
    shutil.rmtree(root, ignore_errors=True)
print("PASS", flush=True)
os._exit(0)
