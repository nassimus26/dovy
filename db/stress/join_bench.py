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
ap.add_argument("--processes", type=int, default=4)
a = ap.parse_args()
cases = a.cases.split(",")
need = set(cases) | ({"stream", "pg", "my"} if "all" in cases else set())
root = tempfile.mkdtemp(prefix="join-bench-")
os.chmod(root, 0o755)
running = []


def port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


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
    import threading

    took = []

    def one(n):
        mine, i = [], n * 10_000_000
        plain = case.startswith("pg-")
        c = psycopg.connect(host="127.0.0.1", port=pp if plain else dp, user="postgres" if plain else "dovy", dbname="postgres" if plain else "dovy", autocommit=True)
        c.prepare_threshold = 0
        begun.wait()
        while time.time() < end.value:
            i += 1
            t = time.perf_counter()
            if case == "pg-plain":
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
    out.put(took)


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
        wait(ask).execute("create table sold (id bigint primary key, at timestamptz not null default clock_timestamp())")
        at["pg"] = adapter("pg-adapter", [f"{a.bin}/dovy-join-postgres", "--database", f"postgres://postgres@127.0.0.1:{pp}/postgres", "--work"], dp)
    if "my" in need:
        import pymysql

        mp = port()
        me = ["--user=root"] if os.getuid() == 0 else []
        os.mkdir(f"{root}/my")
        subprocess.run(["mysqld", "--no-defaults", "--initialize-insecure", f"--datadir={root}/my/data", f"--log-error={root}/my-init.log"] + me, check=True)
        start("mysql", ["mysqld", "--no-defaults", f"--datadir={root}/my/data", f"--port={mp}", "--bind-address=127.0.0.1", f"--socket={root}/my/s", "--mysqlx=0", f"--pid-file={root}/my/pid", "--skip-log-bin", "--max-connections=300", "--innodb-buffer-pool-size=512M"] + me)
        c = wait(lambda: pymysql.connect(host="127.0.0.1", port=mp, user="root", autocommit=True)).cursor()
        c.execute("create database shop")
        c.execute("create table shop.sold (id bigint primary key)")
        at["my"] = adapter("my-adapter", [f"{a.bin}/dovy-join-mysql", "--database", f"mysql://root@127.0.0.1:{mp}/shop?ssl-mode=disabled", "--work"], dp)
    if "stream" in need:
        from confluent_kafka.admin import AdminClient, NewTopic

        sp = port()
        start("stream", [f"{a.bin}/dovy-stream", "--data", f"{root}/s", "--listen", f"127.0.0.1:{sp}", "--no-auto-create"])
        time.sleep(1)
        for f in AdminClient({"bootstrap.servers": f"127.0.0.1:{sp}", "log_level": 0}).create_topics([NewTopic("sold", 6, 1)]).values():
            f.result()
        at["stream"] = adapter("stream-adapter", [f"{a.bin}/dovy-join-stream", "--nodes", f"127.0.0.1:{sp}"], dp)
    start("db", [f"{a.bin}/dovy-db", "--data", f"{root}/d", "--listen", f"127.0.0.1:{dp}"])
    d = wait(lambda: psycopg.connect(host="127.0.0.1", port=dp, user="dovy", dbname="dovy", autocommit=True))
    d.execute("create table orders (id bigint primary key)")
    for name, where in at.items():
        wait(lambda: d.execute(f"create participant {name} with (url = 'http://127.0.0.1:{where}', secret = 'a secret for the bench test')"))
    first = 1
    for case in cases:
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
                took = sorted(t for _ in ps for t in out.get())
                for p in ps:
                    p.join()
                locked = None
                if case in ("pg", "all", "pg-2pc"):
                    locked = ask().execute("select percentile_cont(0.5) within group (order by extract(epoch from pg_xact_commit_timestamp(xmin) - at)) from sold").fetchone()[0]
                seen.append((len(took) / a.seconds, took[len(took) // 2] * 1000, took[int(len(took) * 0.99)] * 1000, float(locked or 0) * 1000))
            seen.sort()
            r = seen[len(seen) // 2]
            print(f"{case:9} {n:3} clients: {r[0]:8.0f} a second, {r[1]:7.2f} ms, slowest 1% {r[2]:7.2f} ms" + (f", locked {r[3]:6.2f} ms" if r[3] else "") + f"   ({seen[0][0]:.0f} to {seen[-1][0]:.0f})", flush=True)
finally:
    for p in reversed(running):
        p.send_signal(signal.SIGKILL if "postgres" not in str(p.args) else signal.SIGQUIT)
    for p in running:
        p.wait()
    shutil.rmtree(root, ignore_errors=True)
