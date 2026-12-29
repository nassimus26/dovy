# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""Inserts into a Dovy-DB cluster of 1, 3 and 5 nodes, with keys that grow
and with keys at random.

    python3 bench/cluster/run.py DOVY_DB_BINARY [--nodes 1,3,5] [--cpus 0.5] [--seconds 20]

Every node is a container of its own, held to the same share of a
processor, so that a node more is a machine more; the disk and the
loopback network are shared. README.md says what that does and does not
prove. It needs Docker and nothing but the standard library.
"""

import argparse
import json
import multiprocessing
import os
import random
import socket
import struct
import subprocess
import sys
import threading
import time

IMAGE = "postgres:17"  # any image with glibc and libssl will do
VALUE = "v" * 100
# A node that used its share waits for the next period: a short one, so that
# it runs like a slower processor instead of stopping for 50 ms at a time.
PERIOD = 5000  # microseconds


class Pg:
    """PostgreSQL's wire protocol, simple queries, no password."""

    def __init__(self, port):
        self.s = socket.create_connection(("127.0.0.1", port), timeout=30)
        self.s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.f = self.s.makefile("rb", 1 << 14)
        body = struct.pack("!I", 196608) + b"user\0postgres\0database\0postgres\0\0"
        self.s.sendall(struct.pack("!I", len(body) + 4) + body)
        self.answer()

    def answer(self):
        rows, error = [], None
        while True:
            head = self.f.read(5)
            if len(head) < 5:
                raise ConnectionError("the node closed the connection")
            kind, size = head[:1], struct.unpack("!I", head[1:])[0] - 4
            body = self.f.read(size)
            if kind == b"D":
                n, at, row = struct.unpack("!H", body[:2])[0], 2, []
                for _ in range(n):
                    k = struct.unpack("!i", body[at:at + 4])[0]
                    at += 4
                    row.append(None if k < 0 else body[at:at + k].decode())
                    at += max(k, 0)
                rows.append(row)
            elif kind == b"E":
                error = body.replace(b"\0", b" ").decode()
            elif kind == b"Z":
                return rows, error

    def query(self, sql):
        b = sql.encode() + b"\0"
        self.s.sendall(b"Q" + struct.pack("!I", len(b) + 4) + b)
        return self.answer()


def clients(ports, table, kind, first, step, threads, warm, seconds, out):
    """`threads` clients, each inserting one row a statement."""
    counts, late, failed = [0] * threads, [], [0] * threads
    start = time.time() + 0.5

    def run(i):
        c = Pg(ports[(first + i) % len(ports)])
        rng = random.Random(first + i)
        n = first + i
        time.sleep(max(0, start - time.time()))
        begin, end = start + warm, start + warm + seconds
        while True:
            t = time.time()
            if t >= end:
                return
            if kind == "growing":
                key, n = n, n + step
            else:
                key = rng.getrandbits(62)
            _, error = c.query(f"insert into {table} values ({key}, '{VALUE}')")
            if t >= begin:
                if error:
                    failed[i] += 1
                else:
                    counts[i] += 1
                    late.append(time.time() - t)

    ts = [threading.Thread(target=run, args=(i,)) for i in range(threads)]
    for t in ts:
        t.start()
    for t in ts:
        t.join()
    out.put((sum(counts), sum(failed), late))


def main():
    a = argparse.ArgumentParser()
    a.add_argument("binary")
    a.add_argument("--nodes", default="1,3,5")
    a.add_argument("--cpus", default="0.5")
    a.add_argument("--clients", type=int, default=64)
    a.add_argument("--warm", type=int, default=20)
    a.add_argument("--seconds", type=int, default=20)
    a.add_argument("--kinds", default="random,growing")
    a.add_argument("--with", dest="options", default="", help="what follows `with` in the table, for keys that grow")
    a.add_argument("--data", default="/var/tmp/dovy-cluster-bench")
    a = a.parse_args()
    for nodes in map(int, a.nodes.split(",")):
        for kind in a.kinds.split(","):
            names = [f"dovy-bench-{i}" for i in range(1, nodes + 1)]
            ports = [16000 + i for i in range(1, nodes + 1)]
            subprocess.run(["docker", "rm", "-f", *[f"dovy-bench-{i}" for i in range(1, 10)]], capture_output=True)
            subprocess.run(["docker", "run", "--rm", "-v", f"{a.data}:/d", IMAGE, "bash", "-c", "rm -rf /d/[1-9]"], check=True)
            for i in range(1, nodes + 1):
                more = [] if nodes == 1 else ["--node-id", str(i), "--cluster", f"127.0.0.1:{17000 + i}", "--seeds", "127.0.0.1:17001", "--nodes", str(nodes), "--replicas", "3"]
                subprocess.run(["docker", "run", "-d", "--name", names[i - 1], "--network", "host", "--cpu-period", str(PERIOD), "--cpu-quota", str(int(PERIOD * float(a.cpus))), "--user", "root", "-v", f"{os.path.abspath(a.binary)}:/dovy-db:ro", "-v", f"{a.data}:/d", "--entrypoint", "/dovy-db", IMAGE, "--listen", f"127.0.0.1:{ports[i - 1]}", "--data", f"/d/{i}", "--trust", *more], check=True, capture_output=True)
            for p in ports:
                for _ in range(120):
                    try:
                        _, error = Pg(p).query("select 1")
                        if not error:
                            break
                    except OSError:
                        pass
                    time.sleep(0.5)
                else:
                    sys.exit(subprocess.run(["docker", "logs", names[0]], capture_output=True, text=True).stdout)
            options = f" with ({a.options})" if a.options and kind == "growing" else ""
            for _ in range(60):
                _, error = Pg(ports[0]).query(f"create table t (id bigint primary key, v text){options}")
                if not error:
                    break
                time.sleep(0.5)
            else:
                sys.exit(error)
            out, groups = multiprocessing.Queue(), 4
            each = a.clients // groups
            ps = [multiprocessing.Process(target=clients, args=(ports, "t", kind, g * each, a.clients, each, a.warm, a.seconds, out)) for g in range(groups)]
            for p in ps:
                p.start()
            time.sleep(a.warm)
            before = [usage(n) for n in names]
            time.sleep(a.seconds)
            spent = [round((usage(n) - b) / a.seconds, 2) for n, b in zip(names, before)]
            got = [out.get() for _ in ps]
            for p in ps:
                p.join()
            late = sorted(x for g in got for x in g[2])
            print(json.dumps({"nodes": nodes, "keys": kind + (" spread" if options else ""), "inserts_per_s": round(sum(g[0] for g in got) / a.seconds), "failed": sum(g[1] for g in got), "p50_ms": round(late[len(late) // 2] * 1000, 1), "p99_ms": round(late[int(len(late) * 0.99)] * 1000, 1), "cpu_by_node": spent}), flush=True)
            subprocess.run(["docker", "rm", "-f", *names], capture_output=True)


def usage(name):
    """The processor seconds a container took so far."""
    id = subprocess.run(["docker", "inspect", "-f", "{{.State.Pid}}", name], capture_output=True, text=True).stdout.strip()
    f = open(f"/proc/{id}/stat").read().rsplit(")", 1)[1].split()
    return (int(f[11]) + int(f[12])) / os.sysconf("SC_CLK_TCK")


if __name__ == "__main__":
    main()
