#!/usr/bin/env python3
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Runs the same small web service in every language, over one PostgreSQL
server, and measures requests per second, the slowest 1 % and memory.

README.md in this directory says what is measured and how to run it."""

import argparse
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
PORT, DB_PORT = 18080, 15433
TESTS = [
    ("json", "JSON", "/json"),
    ("db", "One query", "/db"),
    ("queries", "20 queries", "/queries?n=20"),
    ("updates", "20 updates", "/updates?n=20"),
]
env = os.environ
env["DOTNET_CLI_TELEMETRY_OPTOUT"] = "1"


def servers(out):
    """Language: (directory, build command, run command)."""
    e = lambda name, default: env.get(name, default)
    java = e("BENCH_JAVA", "java")
    dovy = e("BENCH_DOVY", "dovy")
    php = e("BENCH_PHP", "php")
    return {
        "Dovy": ("dovy", f"{dovy} build --release --cpu x86-64-v3 -o {out}/dovy", f"{out}/dovy"),
        "C": ("c", f"{e('BENCH_CLANG', 'clang')} -O3 -march=x86-64-v3 -Wall -Wextra -DH2O_USE_LIBUV=0 --sysroot=/ main.c "
              f"-I/usr/include/postgresql -o {out}/c -lh2o-evloop -lpq -lssl -lcrypto -lz -lm", f"{out}/c"),
        "Rust": ("rust", f"cargo build --release -q --target-dir {out}/rust", f"{out}/rust/release/web"),
        "Go": ("go", f"CGO_ENABLED=0 GOAMD64=v3 {e('BENCH_GO', 'go')} build -o {out}/go .", f"{out}/go"),
        "Zig": ("zig", f"{e('BENCH_ZIG', 'zig')} build -Doptimize=ReleaseFast -Dcpu=x86_64_v3 --prefix {out}/zig",
                f"{out}/zig/bin/web"),
        "Mk": ("mk", f"{e('BENCH_MK', 'mk')} build -release -cpu x86-64-v3 -o {out}/mk", f"{out}/mk $PORT $DB_PORT"),
        "Blood": ("blood", f"{e('BENCH_BLOOD', 'blood')} build main.blood -o {out}/blood", f"{out}/blood"),
        "Java": ("java", f"JAVA_HOME={os.path.dirname(os.path.dirname(e('BENCH_JAVAC', '/usr/bin/javac')))} mvn -q -B package "
                 f"-Dout={out}/java", f"{java} -cp '{out}/java/web.jar:{out}/java/lib/*' Main"),
        "C#": ("csharp", f"{e('BENCH_DOTNET', 'dotnet')} publish -c Release -o {out}/cs --artifacts-path {out}/csobj",
               # Code compiled for this machine from the start, and answers
               # handled by the thread that read them: no handler blocks.
               f"env DOTNET_ReadyToRun=0 DOTNET_SYSTEM_NET_SOCKETS_INLINE_COMPLETIONS=1 {out}/cs/web"),
        "JavaScript": ("javascript", f"PATH={os.path.dirname(e('BENCH_NODE', '/usr/bin/node'))}:$PATH npm ci --silent --no-fund --no-audit", f"{e('BENCH_NODE', 'node')} main.js"),
        "PHP": ("php", "composer install -q --no-dev -o", f"{php} -d opcache.enable_cli=1 -d opcache.jit=tracing "
                "-d opcache.jit_buffer_size=128M -d memory_limit=-1 main.php start"),
        "Python": ("python", f"{e('BENCH_PYTHON', 'python3')} -m venv {out}/python && "
                   f"{out}/python/bin/pip install -q -r requirements.txt", f"{out}/python/bin/python main.py"),
        "FastAPI": ("fastapi", f"{e('BENCH_PYTHON', 'python3')} -m venv {out}/fastapi && "
                    f"{out}/fastapi/bin/pip install -q -r requirements.txt", f"{out}/fastapi/bin/python main.py"),
    }


class Database:
    """A PostgreSQL server of our own, in memory, on its own cores."""

    def __init__(self, cores):
        self.dir = tempfile.mkdtemp(prefix="web-db-", dir="/dev/shm" if os.path.isdir("/dev/shm") else None)
        found = env.get("PG_BIN") or subprocess.run(["pg_config", "--bindir"], capture_output=True, text=True).stdout.strip()
        self.bin = found
        self.user = ["runuser", "-u", "postgres", "--"] if os.geteuid() == 0 else []
        if self.user:
            shutil.chown(self.dir, "postgres")
        data = self.dir + "/data"
        self.run([f"{found}/initdb", "-D", data, "-U", "bench", "-A", "trust", "-E", "UTF8", "--locale=C"])
        options = {"port": DB_PORT, "listen_addresses": "127.0.0.1", "unix_socket_directories": self.dir,
                   "max_connections": 200, "shared_buffers": "256MB", "fsync": "off", "synchronous_commit": "off",
                   "full_page_writes": "off", "jit": "off", "autovacuum": "off", "max_wal_size": "4GB"}
        with open(data + "/postgresql.conf", "a") as f:
            f.writelines(f"{k} = '{v}'\n" for k, v in options.items())
        self.server = subprocess.Popen(["taskset", "-c", cores, *self.user, f"{found}/postgres", "-D", data],
                                       cwd="/", stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        for _ in range(100):
            if subprocess.run([f"{found}/pg_isready", "-q", "-h", "127.0.0.1", "-p", str(DB_PORT)]).returncode == 0:
                break
            time.sleep(0.1)
        self.sql("create database bench", "postgres")

    def run(self, command):
        subprocess.run([*self.user, *command], check=True, cwd="/", stdout=subprocess.DEVNULL)

    def sql(self, text, database="bench", file=False):
        command = ["psql", "-h", "127.0.0.1", "-p", str(DB_PORT), "-U", "bench", "-d", database, "-qAt", "-v", "ON_ERROR_STOP=1"]
        return subprocess.run([*command, "-f" if file else "-c", text], check=True, capture_output=True, text=True).stdout

    def close(self):
        self.server.terminate()
        self.server.wait()
        shutil.rmtree(self.dir, ignore_errors=True)


class DovyDatabase(Database):
    """Dovy-DB in its place, on the same cores and in memory too. It syncs its
    log at each commit: it has no setting that leaves that out."""

    def __init__(self, cores):
        self.dir = tempfile.mkdtemp(prefix="web-db-", dir="/dev/shm" if os.path.isdir("/dev/shm") else None)
        self.user = []
        self.server = subprocess.Popen(["taskset", "-c", cores, env.get("BENCH_DOVYDB", "dovy-db"), "--data", self.dir + "/data",
                                        "--listen", f"127.0.0.1:{DB_PORT}", "--trust"], stdout=subprocess.DEVNULL)
        for _ in range(100):
            try:
                self.sql("select 1")
                break
            except subprocess.CalledProcessError:
                time.sleep(0.1)

    def sql(self, text, database="bench", file=False):
        if not file:
            return super().sql(text, database)
        # The table of world.sql, without `generate_series`.
        rows = [f"({n}, {1 + n * 7919 % 10000})" for n in range(1, 10001)]
        for text in ["drop table if exists world", "create table world (id integer primary key, random_number integer not null)",
                     *(f"insert into world values {', '.join(rows[i:i + 1000])}" for i in range(0, 10000, 1000))]:
            super().sql(text)


def get(path):
    with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(f"http://127.0.0.1:{PORT}{path}", timeout=5) as r:
        assert "application/json" in r.headers["Content-Type"], r.headers["Content-Type"]
        return json.loads(r.read())


def check(db):
    """The answers that every server must give."""
    assert get("/json") == {"message": "Hello, World!"}
    numbers = lambda: {int(i): int(n) for i, n in (line.split("|") for line in db.sql("select * from world").split())}
    world = numbers()
    seen = [get("/db") for _ in range(20)]
    assert all(set(r) == {"id", "randomNumber"} and world[r["id"]] == r["randomNumber"] for r in seen), seen
    assert len({r["id"] for r in seen}) > 10, "the rows are not random"
    for n, count in (("20", 20), ("0", 1), ("501", 500)):
        rows = get(f"/queries?n={n}")
        assert len(rows) == count and all(world[r["id"]] == r["randomNumber"] for r in rows), (n, len(rows))
    rows = get("/updates?n=20")
    after = numbers()
    assert len({r["id"] for r in rows}) == 20, rows
    assert all(after[r["id"]] == r["randomNumber"] for r in rows), rows
    assert sum(after[i] != world[i] for i in world) in range(17, 21), "the rows were not changed"


def tree(pid):
    """A process and those it started."""
    found, parents = [pid], {}
    for p in filter(str.isdigit, os.listdir("/proc")):
        try:
            with open(f"/proc/{p}/stat") as f:
                parents.setdefault(int(f.read().rsplit(")", 1)[1].split()[1]), []).append(int(p))
        except OSError:
            pass
    for p in found:
        found += parents.get(p, [])
    return found


def memory(pids):
    """MiB, where memory that several processes share counts once."""
    total = 0
    for p in pids:
        try:
            with open(f"/proc/{p}/smaps_rollup") as f:
                total += int(re.search(r"^Pss:\s+(\d+)", f.read(), re.M)[1])
        except (OSError, TypeError):
            pass
    return total / 1024


def seconds(pids):
    """The processor time that the processes have used."""
    total = 0
    for p in pids:
        try:
            with open(f"/proc/{p}/stat") as f:
                fields = f.read().rsplit(")", 1)[1].split()
            total += int(fields[11]) + int(fields[12])
        except OSError:
            pass
    return total / os.sysconf("SC_CLK_TCK")


UNITS = {"us": 0.001, "ms": 1.0, "s": 1000.0, "m": 60000.0}


def load(path, users, duration, cores):
    n = len(cores.split(","))
    command = ["taskset", "-c", cores, "wrk", "--latency", "-t", str(n), "-c", str(users), "-d", f"{duration}s",
               f"http://127.0.0.1:{PORT}{path}"]
    text = subprocess.run(command, capture_output=True, text=True, check=True).stdout
    at = lambda share: (lambda m: float(m[1]) * UNITS[m[2]])(re.search(rf"^\s+{share}%\s+([\d.]+)(\w+)", text, re.M))
    failed = [m[0] for m in re.finditer(r"Non-2xx.*|Socket errors.*", text)]
    return {"rate": float(re.search(r"Requests/sec:\s+([\d.]+)", text)[1]), "p50": at(50), "p99": at(99), "failed": failed}


def measure(name, server, db, args):
    directory, _, command = server
    db.sql(f"{HERE}/world.sql", file=True)
    values = dict(env, PORT=str(PORT), DB_PORT=str(DB_PORT), DOTNET_gcServer="0", DB_WRITE=args.write)
    for other in ("JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS"):
        values.pop(other, None)
    log = open(f"{args.out}/{directory}.log", "w")
    process = subprocess.Popen(["taskset", "-c", args.server_cores, "sh", "-c", "exec " + command], cwd=f"{HERE}/{directory}",
                               env=values, stdout=log, stderr=log, start_new_session=True)
    try:
        for _ in range(100):
            try:
                get("/json")
                break
            except OSError:
                if process.poll() is not None:
                    raise RuntimeError(f"it stopped: see {log.name}")
                time.sleep(0.1)
        check(db)
        result = {}
        for key, _, path in TESTS:
            if args.tests and key not in args.tests.split(","):
                continue
            if args.warm:
                load(path, args.users, args.warm, args.load_cores)
            runs = []
            for _ in range(args.runs):
                pids = tree(process.pid)
                used = seconds(pids)
                run = load(path, args.users, args.seconds, args.load_cores)
                run["cpu"] = (seconds(pids) - used) / args.seconds
                run["memory"] = memory(pids)
                runs.append(run)
            runs.sort(key=lambda r: r["rate"])
            result[key] = dict(runs[len(runs) // 2], spread=[runs[0]["rate"], runs[-1]["rate"]])
            db.sql("vacuum world")
        return result
    finally:
        try:
            os.killpg(process.pid, signal.SIGTERM)
            process.wait(3)
        except (subprocess.TimeoutExpired, ProcessLookupError):
            pass
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        process.wait()


def report(results):
    lines = []
    columns = [("Requests per second", "rate", "{:,.0f}"), ("The slowest 1 %, in milliseconds", "p99", "{:.2f}"),
               ("Memory, in MiB", "memory", "{:.0f}"), ("Processor cores used by the server", "cpu", "{:.2f}")]
    for title, key, form in columns:
        lines += [f"{title}:", "", "| Language | " + " | ".join(t for _, t, _ in TESTS) + " |", "|---" * (len(TESTS) + 1) + "|"]
        for name, result in results.items():
            cells = [form.format(result[t][key]) if t in result else "" for t, _, _ in TESTS]
            lines.append(f"| {name} | " + " | ".join(cells) + " |")
        lines.append("")
    return "\n".join(lines)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--only", help="languages, separated by commas")
    p.add_argument("--database", choices=["postgresql", "dovydb"], default="postgresql",
                   help="dovydb: Dovy-DB, the program that BENCH_DOVYDB names, with the service in Dovy")
    p.add_argument("--write", choices=["update", "upsert"], help="how the service in Dovy writes: dovydb needs `upsert`")
    p.add_argument("--tests", help="json,db,queries,updates")
    p.add_argument("--users", type=int, default=64, help="connections open at once")
    p.add_argument("--seconds", type=int, default=10)
    p.add_argument("--warm", type=int, default=10, help="seconds of load before the measure")
    p.add_argument("--runs", type=int, default=3, help="the median is kept")
    p.add_argument("--quick", action="store_true", help="one run of 2 seconds: checks the answers")
    p.add_argument("--server-cores", default="0")
    p.add_argument("--db-cores", default="1,2")
    p.add_argument("--load-cores", default="3")
    p.add_argument("--no-build", action="store_true")
    p.add_argument("--out", default="/tmp/dovy-web", help="a directory for the programs built and the results")
    args = p.parse_args()
    if args.quick:
        args.seconds, args.warm, args.runs = 2, 1, 1
    if args.database == "dovydb":
        args.only = args.only or "Dovy"
        args.write = "upsert"
    args.write = args.write or "update"
    os.makedirs(args.out, exist_ok=True)
    chosen = servers(args.out)
    if args.only:
        chosen = {n: chosen[n] for n in args.only.split(",")}
    results, broken = {}, []
    if not args.no_build:
        for name, (directory, build, _) in list(chosen.items()):
            if subprocess.run(build, shell=True, cwd=f"{HERE}/{directory}").returncode:
                print(f"{name}: it does not build", file=sys.stderr)
                broken.append(name)
                del chosen[name]
    db = (DovyDatabase if args.database == "dovydb" else Database)(args.db_cores)
    try:
        for name, server in chosen.items():
            try:
                results[name] = measure(name, server, db, args)
                print(name, {k: (round(v["rate"]), round(v["p99"], 2), round(v["cpu"], 2), round(v["memory"]), *v["failed"])
                             for k, v in results[name].items()}, flush=True)
            except Exception as e:
                broken.append(name)
                print(f"{name}: {type(e).__name__}: {e}", file=sys.stderr, flush=True)
    finally:
        db.close()
    with open(f"{args.out}/results.json", "w") as f:
        json.dump(results, f, indent=1)
    print("\n" + report(results))
    sys.exit(1 if broken else 0)


main()
