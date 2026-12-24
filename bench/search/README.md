# Measured: full-text search in Dovy-DB, PostgreSQL and Elasticsearch

The same posts and the same questions, on four indexes: Dovy-DB's own BM25 index (`using search`), its `gin` index over a `tsvector`, PostgreSQL's `gin` index with the same statements, and Elasticsearch. The first two columns rank by BM25, the last two by `ts_rank`.

| | Dovy-DB, `search` index | Elasticsearch | Dovy-DB, `gin` | PostgreSQL, `gin` |
|---|---|---|---|---|
| Load, in batches of 500 (s) | 8.7 | 4.3 | 26.4 | 4.7 |
| Documents a second | 6,648 | 13,467 | 2,186 | 12,395 |
| Updates a second, one at a time | 314 | 504 | 353 | 5,214 |
| On disk (MB) | 112 | 45 | 155 | 114 |
| Server memory after the run (MiB) | 145 | 1460 | 236 | 144 |
| nDCG@10 | 0.2547 | 0.2535 |  | 0.1426 |
| Any word of a question, ranked: p50 / p95 (ms) | 1.21 / 2.62 | 1.40 / 1.72 | 857.03 / 1213.50 | 20.72 / 69.61 |
| All of three words, ranked: p50 / p95 (ms) | 0.26 / 0.69 | 0.88 / 1.13 | 23.63 / 555.83 | 0.47 / 6.66 |
| A phrase, ranked: p50 / p95 (ms) | 0.83 / 4.15 | 0.73 / 1.02 | 6.01 / 252.61 | 0.24 / 3.88 |
| A prefix, ranked: p50 / p95 (ms) | 0.35 / 1.76 | 0.83 / 1.08 | 126.41 / 652.09 | 2.00 / 9.40 |
| Count of all of three words: p50 / p95 (ms) |  |  | 0.53 / 1.53 | 0.31 / 3.40 |
| An empty request: p50 (ms) | 0.12 | 0.62 | 0.25 | 0.02 |

```mermaid
xychart-beta horizontal
    title "Loading 57,638 posts (lower is better)"
    x-axis ["Dovy-DB, search index", "Elasticsearch", "Dovy-DB, gin", "PostgreSQL, gin"]
    y-axis "Seconds" 0 --> 29
    bar [8.67, 4.28, 26.37, 4.65]
```

```mermaid
xychart-beta horizontal
    title "The ten best posts for any word of a question, p50 (lower is better)"
    x-axis ["Dovy-DB, search index", "Elasticsearch", "Dovy-DB, gin", "PostgreSQL, gin"]
    y-axis "Milliseconds" 0 --> 943
    bar [1.21, 1.4, 857.03, 20.72]
```

## Where Dovy-DB loses

- **`ts_rank` over many matches, by about 40 times.** A `tsvector` is kept as text, and ranking reads it for every match: a long question matches most of the corpus, and takes 0.86 s against PostgreSQL's 0.02 s. An application that ranks with `ts_rank` keeps its statements and pays for it as soon as a query matches thousands of rows; the `search` index answers the same question in 1.2 ms, and better (nDCG@10 of 0.25 against 0.14).
- **Loading**: Elasticsearch loads 2 times faster than the `search` index, and PostgreSQL 5.7 times faster than Dovy-DB's `gin`.
- **Updates one at a time**: PostgreSQL does 15 times more a second.
- **Phrases and disk**: Elasticsearch finds phrases a little faster, and four times faster at the 95th percentile. Its store is 2.5 times smaller; Dovy-DB's includes the table.

Where it wins: ranked questions, all-of-three-words and prefixes on the `search` index are as fast as Elasticsearch's or faster, in a tenth of its memory (Elasticsearch was given a heap of 1 GB, which it keeps), with the same quality of ranking.

`ts_rank` gave the same ten posts in the same order as PostgreSQL for 35 of 36 questions; in the other, two posts whose ranks differ in a float's last digit change places. The two BM25 lists share 7 of ten posts on average: Lucene keeps field lengths in one byte, and its English analyzer has a shorter stop list and an older stemmer.

## What was measured

- **Corpus**: [BEIR](https://github.com/beir-cellar/beir)'s FiQA, 57,638 posts about personal finance (44 MB), with 648 questions whose answers people judged. It is downloaded, not kept here: `fiqa.zip`, SHA-256 `32c7df99ed21252fdfb2cf3f5673502a8d245ee0c44c4a133570d92ce2b3ad02`.
- **Machine**: a MacBook with an Apple M5 Pro (18 cores, 24 GB), macOS 26.7.2, Docker 29.7.2. Each server ran alone in a container of 2 processors and 2 GB, the client in another on the same network. **The machine was not idle**: other builds ran beside (load averages of 5 to 15 on 18 cores, in each result file, the highest during Dovy-DB's `gin` run). Read differences under a factor of 1.5 as none.
- **Versions**: Dovy-DB at commit `029c13d8`, built with `dovy build --release` of Dovy 0.5.0 and clang 16; PostgreSQL 17.11; Elasticsearch 9.1.0, one shard, no replica. All with their default settings, but for Elasticsearch's heap and its security and machine learning, turned off.
- **Loading**: 115 statements or bulk requests of 500 posts, each its own transaction, with the index in place; Elasticsearch's time includes a refresh. Its and PostgreSQL's indexes need no more; `vacuum` after it took less than 0.2 s on both databases.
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
