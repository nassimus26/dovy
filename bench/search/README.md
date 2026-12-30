# Measured: full-text search in Dovy-DB, PostgreSQL and Elasticsearch

The same posts and the same questions, on four indexes: Dovy-DB's own BM25 index (`using search`), its `gin` index over a `tsvector`, PostgreSQL's `gin` index with the same statements, and Elasticsearch. The first two columns rank by BM25, the last two by `ts_rank`.

| | Dovy-DB, `search` index | Elasticsearch | Dovy-DB, `gin` | PostgreSQL, `gin` |
|---|---|---|---|---|
| Load, in batches of 500 (s) | 25.5 | 5.0 | 30.8 | 6.4 |
| Documents a second | 2,260 | 11,621 | 1,870 | 9,006 |
| Updates a second, one at a time | 347 | 374 | 374 | 1,420 |
| On disk (MB) | 112 | 45 | 151 | 114 |
| Server memory after the run (MiB) | 154 | 1462 | 165 | 144 |
| nDCG@10 | 0.2547 | 0.2535 |  | 0.1426 |
| Any word of a question, ranked: p50 / p95 (ms) | 3.38 / 6.05 | 2.18 / 2.58 | 6.40 / 12.23 | 22.25 / 60.46 |
| All of three words, ranked: p50 / p95 (ms) | 1.31 / 2.11 | 1.47 / 1.88 | 4.03 / 9.95 | 0.94 / 12.04 |
| A phrase, ranked: p50 / p95 (ms) | 4.87 / 16.55 | 1.29 / 1.67 | 8.90 / 36.17 | 0.53 / 6.86 |
| A prefix, ranked: p50 / p95 (ms) | 1.78 / 3.76 | 1.28 / 1.51 | 4.09 / 11.20 | 3.85 / 19.18 |
| Count of all of three words: p50 / p95 (ms) |  |  | 2.79 / 4.83 | 0.49 / 4.50 |
| An empty request: p50 (ms) | 0.20 | 0.60 | 0.10 | 0.07 |

```mermaid
xychart-beta horizontal
    title "Loading 57,638 posts (lower is better)"
    x-axis ["Dovy-DB, search index", "Elasticsearch", "Dovy-DB, gin", "PostgreSQL, gin"]
    y-axis "Seconds" 0 --> 34
    bar [25.5, 4.96, 30.83, 6.4]
```

```mermaid
xychart-beta horizontal
    title "The ten best posts for any word of a question, p50 (lower is better)"
    x-axis ["Dovy-DB, search index", "Elasticsearch", "Dovy-DB, gin", "PostgreSQL, gin"]
    y-axis "Milliseconds" 0 --> 24
    bar [3.38, 2.18, 6.4, 22.25]
```

## Loading since then

The table is of 24 December. Five days later, on another machine (4 cores of a cloud server, 2 for each side, PostgreSQL tuned), Dovy-DB loads the same posts at 7,823 a second with the `gin` index and 7,316 with the `search` index, and PostgreSQL at 7,439. The server before that work took 17.0 s there for what now takes 7.9 s. [Every number, also where PostgreSQL leads](../results/2026-12-29-dovy-db-vs-postgres-linux-x64.md).

## Where Dovy-DB loses

As measured on 24 December:


- **Loading**: Elasticsearch loads 5 times faster than the `search` index, and PostgreSQL 5 times faster than Dovy-DB's `gin`. Dovy-DB's loading also suffers the most from a busy machine: from 12 to 30 s for `search` and 19 to 35 s for `gin` over the three runs, against 4.5 to 6.6 s for PostgreSQL.
- **Updates one at a time**: PostgreSQL does 4 times more a second here, and did 15 times more on a quieter machine.
- **`gin` when few rows match**: PostgreSQL answers all-of-three-words 4 times faster, a phrase 17 times and a count 6 times. Both are under 10 ms at the median.
- **Phrases and disk**: Elasticsearch finds phrases 4 times faster than the `search` index, 10 times at the 95th percentile. Its store is 2.5 times smaller; Dovy-DB's includes the table.
- **Ranked questions**: Elasticsearch was 1.5 times faster in this measurement and Dovy-DB 1.2 times faster in the one before, so read them as equal.

Where it wins: `ts_rank` over many matches takes a third of PostgreSQL's time, and the `search` index ranks as well as Elasticsearch in a tenth of its memory (Elasticsearch was given a heap of 1 GB, which it keeps).

## `ts_rank`, before and after

A `tsvector` used to be stored as text, and ranking read the vector of every match. It is now stored packed, the `gin` index keeps weights, and `order by ts_rank(...) desc limit 10` is ranked from the index: only the rows that can be among the ten are read. The server before (commit `d8bb9588`) and after (`77820b07`) ran in turn, three times each. The middle of the three, in milliseconds at the median over the queries:

| `gin` | Before | After |
|---|---|---|
| Any word of a question, ranked | 875 | 4.2 |
| All of three words, ranked | 23.4 | 1.26 |
| A phrase, ranked | 3.99 | 2.84 |
| A prefix, ranked | 131 | 1.93 |
| Count of all of three words | 0.75 | 0.64 |
| Load (s) | 17.7 | 17.4 |

Loading did not get faster. The `search` index does not use any of this, and the same comparison shows no difference beyond the noise.

`ts_rank` gave the same ten posts in the same order as PostgreSQL for 35 of 36 questions; in the other, two posts whose ranks differ in a float's last digit change places. The two BM25 lists share 7 of ten posts on average: Lucene keeps field lengths in one byte, and its English analyzer has a shorter stop list and an older stemmer.

## What was measured

- **Corpus**: [BEIR](https://github.com/beir-cellar/beir)'s FiQA, 57,638 posts about personal finance (44 MB), with 648 questions whose answers people judged. It is downloaded, not kept here: `fiqa.zip`, SHA-256 `32c7df99ed21252fdfb2cf3f5673502a8d245ee0c44c4a133570d92ce2b3ad02`.
- **Machine**: a MacBook with an Apple M5 Pro (18 cores, 24 GB), macOS 26.7.2, Docker 29.7.2. Each server ran alone in a container of 2 processors and 2 GB, the client in another on the same network. **The machine was not idle**: other programs ran beside. Each run started at a load average of 6 or lower on 18 cores and ended at 5 to 12 (in each result file). Every engine ran three times, in turn, and the table has the run whose loading time is the middle one, by the same rule for all; the same engine's times differ by a factor of up to 3 between runs, so read differences under a factor of 2 as none.
- **Versions**: Dovy-DB at commit `77820b07`, built with `dovy build --release` of Dovy 0.5.0 and clang 16; PostgreSQL 17.11; Elasticsearch 9.1.0, one shard, no replica. All with their default settings, but for Elasticsearch's heap and its security and machine learning, turned off.
- **Loading**: 115 statements or bulk requests of 500 posts, each its own transaction, with the index in place; Elasticsearch's time includes a refresh. Its and PostgreSQL's indexes need no more; `vacuum` after it took 0.3 s or less on both databases.
- **Queries**: the ten best posts, one client, one connection. Every query ran once unmeasured, then three times; each query's median counts, and the table has the median and 95th percentile over the queries: 108 questions (36 for `ts_rank` with any word), and 100 pairs of words taken from the posts for phrases and prefixes. Elasticsearch's request cache was off.
- **nDCG@10** is over all 648 questions, asked as "any of its words". It was not run for Dovy-DB's `gin`, whose lists are PostgreSQL's.
- **Updates**: 1,000 posts changed one by one, each committed.

Not measured: many clients at once, a corpus larger than memory, a cluster.

## Running it

```sh
docker network create search
# one server at a time, each new and empty
docker run -d --rm --name server --network search --cpus 2 --memory 2g -e POSTGRES_HOST_AUTH_METHOD=trust postgres:17
docker run -d --rm --name server --network search --cpus 2 --memory 2g -e discovery.type=single-node \
  -e xpack.security.enabled=false -e xpack.ml.enabled=false -e ES_JAVA_OPTS="-Xms1g -Xmx1g" \
  docker.elastic.co/elasticsearch/elasticsearch:9.1.0
docker run -d --rm --name server --network search --cpus 2 --memory 2g -v $PWD/dovy-db:/dovy-db debian:bookworm-slim \
  /dovy-db --data /data --listen 0.0.0.0:5432 --trust

# postgres (5432), elastic (9200), dovy-gin or dovy-bm25 (5432)
docker run --rm --network search -v $PWD/bench/search:/b -v $PWD/fiqa:/fiqa python:3.13-slim \
  python /b/run.py postgres server:5432 /fiqa --rank-all --out /b/results/DATE/postgres.json
python3 bench/search/report.py bench/search/results/DATE
```

`dovy-db` is `dovy build --release -o dovy-db db/node`, built for Linux. `memory_mib`, `load_average` and Dovy-DB's `store_bytes` were added to the result files from `docker stats`, `sysctl` and `du`.

The results of this page are in `results/2026-12-24-packed`: the table's four files, all twelve runs in `rounds/`, and the old and new servers in `before-after/`. `results/2026-12-24` is the measurement before `tsvector` was packed, one run of each engine.
