# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""What it costs that other products take part in a transaction of Dovy-DB.

    python3 join_bench.py --bin DIR [--with none,stream,pg,my,all] [--clients 1,8,64]
                          [--seconds N] [--rounds N]

DIR is the one of join_chaos.py. Every client inserts one row in Dovy-DB, and
one in each product of the case, in one transaction, all with a sync to disk.
Two cases are PostgreSQL alone, for comparison: `pg-plain` is a row in one
transaction, `pg-2pc` the same with its own `prepare transaction` and `commit
prepared`, sent by the client.

`hot` is not a speed: every client counts one of `--rows` rows up, the same in
PostgreSQL and in MySQL, so transactions wait for each other, some in a circle
over both products. It says how many are committed and refused, and fails when
the rows do not count what was committed.

`circle` is one case by hand: two programs each prepared a part themselves, in
PostgreSQL and in MySQL, and each commit then needs the other's row. It says
how both end, and when.

Prints for each case the transactions a second, the time of one in ms (middle
and slowest 1%), and for how long a row in PostgreSQL stays locked. Take the
middle of several rounds: everything shares one computer.
"""
import argparse, glob, json, multiprocessing, os, shutil, signal, socket, subprocess, tempfile, time
import psycopg

ap = argparse.ArgumentParser()
ap.add_argument("--bin", required=True)
ap.add_argument("--with", dest="cases", default="pg-plain,pg-2pc,none,stream,pg,my,all")
ap.add_argument("--clients", default="1,8,64")
ap.add_argument("--seconds", type=float, default=5)
ap.add_argument("--rounds", type=int, default=3)
ap.add_argument("--rows", type=int, default=4)
ap.add_argument("--processes", type=int, default=4)
a = ap.parse_args()
cases = a.cases.split(",")
need = set(cases) | ({"stream", "pg", "my"} if "all" in cases else {"pg", "my"} if {"hot", "circle"} & set(cases) else set())
root = tempfile.mkdtemp(prefix="join-bench-")
os.chmod(root, 0o755)
running = []


# Below the ports the system gives to clients, so that a server that comes
# back finds its own still free.
given = []


def port():
    while True:
        # Runs beside this one look elsewhere.
        p = 11000 + os.getpid() % 200 * 100 + len(given)
        given.append(p)
        with socket.socket() as s:
            try:
                s.bind(("127.0.0.1", p))
                return p
            except OSError:
                pass


def start(name, cmd, **more):
    running.append(subprocess.Popen(cmd, stdout=open(f"{root}/{name}.log", "w"), stderr=subprocess.STDOUT, cwd="/", **more))


def wait(ask):
    end = time.time() + 60
    while True:
        try:
            return ask()
        except Exception:
            if time.time() > end:
                raise
            time.sleep(0.2)


def adapter(name, args, dovy):
    at = port()
    start(name, args + ["--secret-file", f"{root}/secret", "--listen", f"127.0.0.1:{at}"])
    return at


def client(case, dp, pp, first, count, begun, end, out):
    """`count` clients of one process, in threads."""
    import random, threading

    took, refused = [], []
    random.seed(first)

    def one(n):
        mine, i = [], n * 10_000_000
        plain = case.startswith("pg-")
        c = psycopg.connect(host="127.0.0.1", port=pp if plain else dp, user="postgres" if plain else "dovy", dbname="postgres" if plain else "dovy", autocommit=True)
        c.prepare_threshold = 0
        begun.wait()
        while time.time() < end.value:
            i += 1
            t = time.perf_counter()
            if case == "hot":
                row = random.randrange(a.rows)
                try:
                    c.execute("begin")
                    c.execute("insert into counted values (%s, %s)", (i, row))
                    for q in ("pg", "my"):
                        c.execute("select * from join_transaction(%s, %s)", (q, json.dumps({"sql": "update hot set n = n + 1 where id = ?", "params": [row]})))
                    c.execute("commit")
                except psycopg.Error as e:
                    refused.append((time.perf_counter() - t, str(e)))
                    c.execute("rollback")
                    continue
            elif case == "pg-plain":
                c.execute("insert into sold (id) values (%s)", (i,))
            elif case == "pg-2pc":
                c.execute("begin")
                c.execute("insert into sold (id) values (%s)", (i,))
                c.execute(f"prepare transaction 'bench-{i}'", prepare=False)
                c.execute(f"commit prepared 'bench-{i}'", prepare=False)
            elif case == "none":
                c.execute("begin")
                c.execute("insert into orders values (%s)", (i,))
                c.execute("commit")
            else:
                c.execute("begin")
                c.execute("insert into orders values (%s)", (i,))
                for q in ("stream", "pg", "my") if case == "all" else (case,):
                    work = {"topic": "sold", "key": str(i), "value": str(i)} if q == "stream" else {"sql": "insert into sold (id) values (?)", "params": [i]}
                    c.execute("select * from join_transaction(%s, %s)", (q, json.dumps(work)))
                c.execute("commit")
            mine.append(time.perf_counter() - t)
        took.extend(mine)

    ts = [threading.Thread(target=one, args=(first + k,)) for k in range(count)]
    for t in ts:
        t.start()
    for t in ts:
        t.join()
    out.put((took, refused))


try:
    open(f"{root}/secret", "w").write("a secret for the bench test")
    dp, pp = port(), port()
    at = {}
    if need & {"pg", "pg-plain", "pg-2pc"}:
        pg_bin = os.path.dirname(sorted(glob.glob("/usr/lib/postgresql/*/bin/initdb") or [shutil.which("initdb") or "/"])[-1])
        as_pg = {"user": "postgres"} if os.getuid() == 0 else {}
        os.mkdir(f"{root}/pg")
        if as_pg:
            shutil.chown(f"{root}/pg", "postgres")
        subprocess.run([f"{pg_bin}/initdb", "-D", f"{root}/pg", "-A", "trust", "-U", "postgres"], check=True, stdout=subprocess.DEVNULL, cwd="/", **as_pg)
        start("postgres", [f"{pg_bin}/postgres", "-D", f"{root}/pg", "-p", str(pp), "-k", "/tmp", "-c", "max_prepared_transactions=1000", "-c", "max_connections=300", "-c", "shared_buffers=512MB", "-c", "track_commit_timestamp=on"], **as_pg)
        ask = lambda: psycopg.connect(host="127.0.0.1", port=pp, user="postgres", dbname="postgres", autocommit=True)
        wait(ask).execute("create table sold (id bigint primary key, at timestamptz not null default clock_timestamp()); create table hot (id int primary key, n bigint not null)")
        ask().execute(f"insert into hot select g, 0 from generate_series(0, {a.rows - 1}) g")
        at["pg"] = adapter("pg-adapter", [f"{a.bin}/dovy-join-postgres", "--database", f"postgres://postgres@127.0.0.1:{pp}/postgres", "--work"], dp)
    if "my" in need:
        import pymysql

        mp = port()
        me = ["--user=root"] if os.getuid() == 0 else []
        os.mkdir(f"{root}/my")
        subprocess.run(["mysqld", "--no-defaults", "--initialize-insecure", f"--datadir={root}/my/data", f"--log-error={root}/my-init.log"] + me, check=True)
        start("mysql", ["mysqld", "--no-defaults", f"--datadir={root}/my/data", f"--port={mp}", "--bind-address=127.0.0.1", f"--socket={root}/my/s", "--mysqlx=0", "--secure-file-priv=NULL", f"--pid-file={root}/my/pid", "--skip-log-bin", "--max-connections=300", "--innodb-buffer-pool-size=512M"] + me)
        c = wait(lambda: pymysql.connect(host="127.0.0.1", port=mp, user="root", autocommit=True)).cursor()
        c.execute("create database shop")
        c.execute("create table shop.sold (id bigint primary key)")
        c.execute("create table shop.hot (id int primary key, n bigint not null)")
        c.execute("insert into shop.hot values " + ", ".join(f"({i}, 0)" for i in range(a.rows)))
        at["my"] = adapter("my-adapter", [f"{a.bin}/dovy-join-mysql", "--database", f"mysql://root@127.0.0.1:{mp}/shop?ssl-mode=disabled", "--work"], dp)
    if "stream" in need:
        from confluent_kafka.admin import AdminClient, NewTopic

        sp = port()
        start("stream", [f"{a.bin}/dovy-broker", "--data", f"{root}/s", "--listen", f"127.0.0.1:{sp}", "--no-auto-create"])
        time.sleep(1)
        admin = AdminClient({"bootstrap.servers": f"127.0.0.1:{sp}", "log_level": 0})
        for f in admin.create_topics([NewTopic("sold", 6, 1)]).values():
            f.result()
        at["stream"] = adapter("stream-adapter", [f"{a.bin}/dovy-join-broker", "--nodes", f"127.0.0.1:{sp}"], dp)
    start("db", [f"{a.bin}/dovy-db", "--data", f"{root}/d", "--listen", f"127.0.0.1:{dp}"])
    d = wait(lambda: psycopg.connect(host="127.0.0.1", port=dp, user="dovy", dbname="dovy", autocommit=True))
    d.execute("create table orders (id bigint primary key)")
    d.execute("create table counted (id bigint primary key, row int)")
    for name, where in at.items():
        wait(lambda: d.execute(f"create participant {name} with (url = 'http://127.0.0.1:{where}', secret = 'a secret for the bench test')"))
    first = 1
    for case in cases:
        if case == "circle":
            import threading

            def one(name, prepare, other):
                c = psycopg.connect(host="127.0.0.1", port=dp, user="dovy", dbname="dovy", autocommit=True)
                c.execute("begin")
                c.execute("insert into counted values (%s, 0)", (1 if name == "pg" else 2,))
                prepare(c.execute("select * from join_transaction(%s)", (name,)).fetchone()[0])
                both.wait()
                c.execute("select * from join_transaction(%s, %s)", (other, json.dumps({"sql": "update hot set n = n + 1 where id = 0"})))
                t = time.perf_counter()
                try:
                    c.execute("commit")
                    end = "committed"
                except psycopg.Error as e:
                    end = f"refused ({str(e)[:110]})"
                print(f"circle    the one that prepared in {name} itself: {end} after {time.perf_counter() - t:.1f} s", flush=True)

            def in_pg(id):
                p = ask()
                for x in ("begin", "update hot set n = n + 1 where id = 0", f"prepare transaction '{id}'"):
                    p.execute(x)

            def in_my(id):
                m = pymysql.connect(host="127.0.0.1", port=mp, user="root", database="shop", autocommit=True)
                for x in (f"xa start '{id}'", "update hot set n = n + 1 where id = 0", f"xa end '{id}'", f"xa prepare '{id}'"):
                    m.cursor().execute(x)
                m.close()

            both = threading.Barrier(2)
            ts = [threading.Thread(target=one, args=x) for x in (("pg", in_pg, "my"), ("my", in_my, "pg"))]
            for t in ts:
                t.start()
            for t in ts:
                t.join()
            time.sleep(1)
            left = len(ask().execute("select 1 from pg_prepared_xacts").fetchall())
            print(f"circle    parts still prepared in PostgreSQL a second later: {left}", flush=True)
            continue
        for n in map(int, a.clients.split(",")):
            seen = []
            for _ in range(a.rounds):
                if case in ("pg", "all", "pg-2pc", "pg-plain"):
                    ask().execute("truncate sold")
                ps, out = [], multiprocessing.Queue()
                begun, end = multiprocessing.Event(), multiprocessing.Value("d", 0)
                k = min(a.processes, n)
                for i in range(k):
                    count = n // k + (i < n % k)
                    ps.append(multiprocessing.Process(target=client, args=(case, dp, pp, first, count, begun, end, out)))
                    first += count
                for p in ps:
                    p.start()
                time.sleep(1)
                end.value = time.time() + a.seconds
                begun.set()
                got = [out.get() for _ in ps]
                took = sorted(t for x in got for t in x[0])
                no = sorted(t for x in got for t, _ in x[1])
                for p in ps:
                    p.join()
                if case == "hot":
                    want = dict(d.execute("select row, count(*) from counted group by row").fetchall())
                    k = pymysql.connect(host="127.0.0.1", port=mp, user="root", database="shop", autocommit=True).cursor()

                    def same():
                        k.execute("select id, n from hot")
                        there = [dict(ask().execute("select id, n from hot").fetchall()), dict(k.fetchall())]
                        if any(x[i] != want.get(i, 0) for x in there for i in range(a.rows)):
                            raise SystemExit(f"FAIL: Dovy-DB committed {want}, but PostgreSQL and MySQL count {there}")

                    time.sleep(1)
                    same()
                    print(f"hot       {n:3} clients, {a.rows} rows: {len(took) / a.seconds:6.0f} a second committed, middle {took[len(took) // 2] * 1000 if took else 0:.0f} ms, longest {took[-1] * 1000 if took else 0:.0f} ms; {len(no)} refused" + (f", after {no[0] * 1000:.0f} to {no[-1] * 1000:.0f} ms, first: {got[0][1][0][1][:120] if got[0][1] else ''}" if no else ""), flush=True)
                    continue
                locked = None
                if case in ("pg", "all", "pg-2pc"):
                    locked = ask().execute("select percentile_cont(0.5) within group (order by extract(epoch from pg_xact_commit_timestamp(xmin) - at)) from sold").fetchone()[0]
                seen.append((len(took) / a.seconds, took[len(took) // 2] * 1000, took[int(len(took) * 0.99)] * 1000, float(locked or 0) * 1000))
            if not seen:
                continue
            seen.sort()
            r = seen[len(seen) // 2]
            print(f"{case:9} {n:3} clients: {r[0]:8.0f} a second, {r[1]:7.2f} ms, slowest 1% {r[2]:7.2f} ms" + (f", locked {r[3]:6.2f} ms" if r[3] else "") + f"   ({seen[0][0]:.0f} to {seen[-1][0]:.0f})", flush=True)
finally:
    for p in reversed(running):
        p.send_signal(signal.SIGQUIT if str(p.args[0]).endswith("/postgres") else signal.SIGKILL)
    for p in running:
        p.wait()
    shutil.rmtree(root, ignore_errors=True)
