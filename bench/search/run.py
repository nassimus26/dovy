# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

"""Full-text search: Dovy-DB, PostgreSQL and Elasticsearch on one corpus.

One engine a run, over a socket, with nothing but the standard library:

    python3 bench/search/run.py ENGINE HOST:PORT FIQA_DIR [--out FILE]

ENGINE is `dovy-gin`, `dovy-bm25`, `postgres` or `elastic`, each run on a
server of its own. FIQA_DIR is BEIR's FiQA (57,638
posts, 648 test queries with judged answers), unpacked. README.md says how
the servers are started. `dovy-gin` and `postgres` run the same statements
(`tsvector`, `ts_rank`); `dovy-bm25` and `elastic` rank by BM25.
"""

import argparse
import http.client
import json
import math
import re
import socket
import struct
import time

BATCH = 500
K = 10
UPDATES = 1000


class Pg:
    """PostgreSQL's wire protocol, simple queries, no password."""

    def __init__(self, host, port):
        self.s = socket.create_connection((host, port))
        self.s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.f = self.s.makefile("rb", 1 << 16)
        body = struct.pack("!I", 196608) + b"user\0postgres\0database\0postgres\0\0"
        self.s.sendall(struct.pack("!I", len(body) + 4) + body)
        self.answer("connect")

    def answer(self, sql):
        rows, error = [], None
        while True:
            head = self.f.read(5)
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
                error = body
            elif kind == b"Z":
                if error:
                    raise SystemExit(f"{sql[:200]}: {error}")
                return rows

    def query(self, sql):
        b = sql.encode() + b"\0"
        self.s.sendall(b"Q" + struct.pack("!I", len(b) + 4) + b)
        return self.answer(sql)


class Es:
    def __init__(self, host, port):
        self.c = http.client.HTTPConnection(host, port)
        self.c.connect()
        self.c.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)

    def call(self, method, path, body=None):
        if body is not None and not isinstance(body, (str, bytes)):
            body = json.dumps(body)
        kind = "application/x-ndjson" if path.startswith("/_bulk") else "application/json"
        self.c.request(method, path, body if body is None or isinstance(body, bytes) else body.encode(), {"Content-Type": kind})
        r = self.c.getresponse()
        got = json.loads(r.read())
        if r.status >= 300 or got.get("errors"):
            raise SystemExit(f"{method} {path}: {str(got)[:400]}")
        return got


def lit(s):
    return "'" + s.replace("'", "''") + "'"


def words(text):
    return re.findall(r"[a-z0-9]+", text.lower())


def ndcg(ranked, judged):
    gain = sum(judged.get(d, 0) / math.log2(i + 2) for i, d in enumerate(ranked[:K]))
    best = sum(g / math.log2(i + 2) for i, g in enumerate(sorted(judged.values(), reverse=True)[:K]))
    return gain / best


def timed(run, inputs):
    """Each input once unmeasured, then three rounds; the median of each
    input's three times, then percentiles over the inputs."""
    for x in inputs:
        run(x)
    times = [[] for _ in inputs]
    for _ in range(3):
        for i, x in enumerate(inputs):
            t = time.perf_counter()
            run(x)
            times[i].append((time.perf_counter() - t) * 1000)
    each = sorted(sorted(t)[1] for t in times)
    return {"p50_ms": round(each[len(each) // 2], 3), "p95_ms": round(each[int(len(each) * 0.95)], 3), "mean_ms": round(sum(each) / len(each), 3)}


def main():
    a = argparse.ArgumentParser()
    a.add_argument("engine", choices=["dovy-gin", "dovy-bm25", "postgres", "elastic"])
    a.add_argument("at")
    a.add_argument("fiqa")
    a.add_argument("--out")
    a.add_argument("--rank-all", action="store_true", help="judge ts_rank on every question")
    a.add_argument("--docs", type=int, default=0, help="only the first of the corpus")
    a = a.parse_args()
    host, port = a.at.split(":")

    docs = []
    for line in open(f"{a.fiqa}/corpus.jsonl", encoding="utf-8"):
        d = json.loads(line)
        docs.append((int(d["_id"]), d["text"].replace("\0", " ")))
    if a.docs:
        docs = docs[:a.docs]
    judged = {}
    for line in list(open(f"{a.fiqa}/qrels/test.tsv"))[1:]:
        q, d, score = line.split("\t")
        judged.setdefault(q, {})[int(d)] = int(score)
    asked = {}
    for line in open(f"{a.fiqa}/queries.jsonl", encoding="utf-8"):
        d = json.loads(line)
        if d["_id"] in judged:
            asked[d["_id"]] = words(d["text"])
    asked = {q: w for q, w in asked.items() if w}
    ids = list(asked)
    # Every sixth for the timings, 108 questions; all of them for ranking.
    some = [asked[q] for q in ids[::6]]
    few = some[::3]
    # Two words that follow each other in a post, neither of them short.
    pairs = []
    for i in range(0, len(docs), max(1, len(docs) // 108)):
        m = re.search(r"\b([a-z]{5,}) ([a-z]{5,})\b", docs[i][1])
        if m:
            pairs.append(m.group(1, 2))
    pairs = pairs[:100]
    out = {"engine": a.engine, "docs": len(docs), "bytes": sum(len(t.encode()) for _, t in docs), "batch": BATCH, "k": K}

    if a.engine == "elastic":
        e = Es(host, int(port))
        out["version"] = e.call("GET", "/")["version"]["number"]
        e.call("PUT", "/docs", {"settings": {"number_of_shards": 1, "number_of_replicas": 0}, "mappings": {"properties": {"body": {"type": "text", "analyzer": "english"}}}})
        t = time.perf_counter()
        for i in range(0, len(docs), BATCH):
            e.call("POST", "/_bulk", "".join(f'{{"index":{{"_index":"docs","_id":"{d}"}}}}\n{json.dumps({"body": x})}\n' for d, x in docs[i:i + BATCH]))
        e.call("POST", "/docs/_refresh")
        out["load_s"] = round(time.perf_counter() - t, 2)

        def ask(q, size=K):
            r = e.call("POST", "/docs/_search?request_cache=false", {"query": q, "size": size, "_source": False, "track_total_hits": size == 0})
            return r["hits"]["total"]["value"] if size == 0 else [int(h["_id"]) for h in r["hits"]["hits"]]

        out["ping"] = timed(lambda _: e.call("GET", "/_cluster/health?local=true"), list(range(50)))
        top = lambda w: ask({"match": {"body": " ".join(w)}})
        out["bm25"] = {
            "ndcg10": round(sum(ndcg(top(asked[q]), judged[q]) for q in ids) / len(ids), 4),
            "top": [top(w) for w in few],
            "any": timed(top, some),
            "all": timed(lambda w: ask({"match": {"body": {"query": " ".join(w[:3]), "operator": "and"}}}), some),
            "phrase": timed(lambda p: ask({"match_phrase": {"body": " ".join(p)}}), pairs),
            "prefix": timed(lambda p: ask({"prefix": {"body": p[0][:5]}}), pairs),
        }
        t = time.perf_counter()
        for d, x in docs[:UPDATES]:
            e.call("PUT", f"/docs/_doc/{d}", {"body": x + " changed"})
        out["updates_per_s"] = round(UPDATES / (time.perf_counter() - t), 1)
        e.call("POST", "/docs/_flush")
        out["store_bytes"] = e.call("GET", "/docs/_stats/store")["_all"]["total"]["store"]["size_in_bytes"]
    else:
        p = Pg(host, int(port))
        out["version"] = p.query("select version()")[0][0]
        surfaces = ["bm25"] if a.engine == "dovy-bm25" else ["gin"]
        for kind in surfaces:
            t_name = f"docs_{kind}"
            # The stored column is PostgreSQL's own advice for ranking: the
            # texts are not parsed again for each match.
            p.query(f"create table {t_name} (id integer primary key, body text" + (", tsv tsvector generated always as (to_tsvector('english', body)) stored)" if kind == "gin" else ")"))
            p.query(f"create index {t_name}_i on {t_name} using " + ("gin (tsv)" if kind == "gin" else "search (body) with (analyzer = english)"))
            r = out[kind] = {}
            t = time.perf_counter()
            for i in range(0, len(docs), BATCH):
                p.query(f"insert into {t_name} (id, body) values " + ",".join(f"({d},{lit(x)})" for d, x in docs[i:i + BATCH]))
            r["load_s"] = round(time.perf_counter() - t, 2)
            t = time.perf_counter()
            p.query(f"vacuum {t_name}" if a.engine != "postgres" else f"vacuum analyze {t_name}")
            r["vacuum_s"] = round(time.perf_counter() - t, 2)
            print(kind, {k: v for k, v in r.items() if k != 'top'}, flush=True)
            if kind == "gin":
                v = "tsv"

                def top(tsq):
                    return [int(x[0]) for x in p.query(f"select id from {t_name} where {v} @@ {tsq} order by ts_rank({v}, {tsq}) desc, id limit {K}")]

                either = lambda w: top(f"to_tsquery('english', {lit(' | '.join(w))})")
                every = lambda w: top(f"to_tsquery('english', {lit(' & '.join(w[:3]))})")
                phrase = lambda q: top(f"phraseto_tsquery('english', {lit(' '.join(q))})")
                prefix = lambda q: top(f"to_tsquery('english', {lit(q[0][:5] + ':*')})")
                r["count"] = timed(lambda w: p.query(f"select count(*) from {t_name} where {v} @@ to_tsquery('english', {lit(' & '.join(w[:3]))})"), some)
            else:
                top = lambda q: [int(x[0]) for x in p.query(f"select id from search('{t_name}_i', {lit(q)}, {K})")]
                # Quoted, so that "or" and "not" in a question are words.
                either = lambda w: top(" OR ".join(f'"{x}"' for x in w))
                every = lambda w: top(" AND ".join(f'"{x}"' for x in w[:3]))
                phrase = lambda q: top('"' + " ".join(q) + '"')
                prefix = lambda q: top(q[0][:5] + "*")
            # `ts_rank` reads every match, most of the corpus for a long
            # question: a third of the questions, and the ranking of these
            # alone unless `--rank-all`.
            r["any"] = timed(either, few if kind == "gin" else some)
            r["top"] = [either(w) for w in few]
            print(kind, {k: v for k, v in r.items() if k != 'top'}, flush=True)
            if kind == "bm25" or a.rank_all:
                r["ndcg10"] = round(sum(ndcg(either(asked[q]), judged[q]) for q in ids) / len(ids), 4)
            r["all"] = timed(every, some)
            r["phrase"] = timed(phrase, pairs)
            r["prefix"] = timed(prefix, pairs)
            t = time.perf_counter()
            for d, x in docs[:UPDATES]:
                p.query(f"update {t_name} set body = {lit(x + ' changed')} where id = {d}")
            r["updates_per_s"] = round(UPDATES / (time.perf_counter() - t), 1)
            print(kind, {k: v for k, v in r.items() if k != 'top'}, flush=True)
        out["ping"] = timed(lambda _: p.query("select 1"), list(range(50)))
        if a.engine == "postgres":
            out["store_bytes"] = int(p.query("select pg_total_relation_size('docs_gin')")[0][0])
            out["index_bytes"] = int(p.query("select pg_relation_size('docs_gin_i')")[0][0])
    text = json.dumps(out, indent=1)
    print(text)
    if a.out:
        open(a.out, "w").write(text + "\n")


main()
