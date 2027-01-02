# A small web service in twelve languages

The same service, written in each language with the server and the PostgreSQL client that its programs usually choose when speed matters. [`web.py`](web.py) builds them, checks every answer, puts them under load and reports requests per second, the slowest 1 %, memory and processor use.

| Address | What it does |
|---|---|
| `/json` | Writes one small object as JSON |
| `/db` | Reads one row, chosen at random |
| `/queries?n=20` | Reads 20 rows, each with a statement of its own |
| `/updates?n=20` | Reads 20 different rows, gives each a new number, and writes them in one statement |

```sh
. /opt/bench-env.sh                    # the toolchains: see ../toolchains/setup.sh
BENCH_DOVY=dovy python3 web.py --quick # two seconds each: checks the answers
BENCH_DOVY=dovy python3 web.py         # the measure: about 45 minutes
```

It needs PostgreSQL 16 or later, [`wrk`](https://github.com/wg/wrk), Maven, Composer, and for C the headers of h2o and libpq (`apt install wrk maven composer libpq-dev libh2o-evloop-dev`).

<details><summary>What each language uses</summary>

| Language | Server | PostgreSQL client | Connections |
|---|---|---|---|
| Dovy | `http` of the standard library, a fiber for each user | `postgres` of this repository, requests share a connection | 4 |
| C | libh2o | libpq in pipeline mode, requests share a connection | 8 |
| Rust | actix-web | tokio-postgres, requests share a connection | 8 |
| Go | fasthttp | pgx, statements of a request sent together | 32 |
| Zig | http.zig, 32 threads | libpq in pipeline mode, statements of a request sent together | 32 |
| Mk | `std.http`, a task for each user | the kit `pg`, statements of a request sent together | 32 |
| Blood | `http`, 32 reactors | `pg`, statements of a request sent together | 32 |
| Java | Vert.x | its reactive client, requests share a connection | 8 |
| C# | Kestrel | Npgsql, statements of a request sent together | 32 |
| JavaScript | `node:http` | Postgres.js, requests share a connection | 8 |
| PHP | Workerman, 16 processes | PDO, which waits for each statement | 16 |
| Python | Granian, uvloop | asyncpg, statements of a request sent together | 16 |
| Python, FastAPI | uvicorn with uvloop and httptools | asyncpg, statements of a request sent together | 16 |

Python is there twice: Granian alone is the fastest we know, FastAPI is what most of its programs use. FastAPI runs as its documentation advises for speed: one process for each core, no access log, and answers of a declared type, which Pydantic writes as JSON. Versions: FastAPI 0.170.9, uvicorn 0.58.0, httptools 0.9.0, uvloop 0.24.0, asyncpg 0.32.0, Granian 3.0.0.

</details>

<details><summary>The rules</summary>

- **The same work and the same answers.** Before the load, `web.py` reads the answers of every address, compares the rows with the database, tries numbers of rows out of range, and looks for the new numbers after an update.
- **Every row has its own statement**, prepared once. A client may send the statements of a request together, and those of several requests, as programs in that language do.
- **Each program has one processor core**, PostgreSQL has two and the load has one, so that nobody waits for a core of another. `--server-cores`, `--db-cores` and `--load-cores` change that on a larger machine.
- **The database is the same for all**: in memory, made again for each language, without waiting for the disk.
- **Runtimes that compile while they run are warm**: 10 seconds of load before each measure, then the median of three runs of 10 seconds, with 64 users who ask again as soon as they are answered.

</details>

<details><summary>How to read the figures</summary>

- **Processor use below 1.00** means that the server was not the limit: with C on `/json` it is the load generator, and with updates it is PostgreSQL.
- **The slowest 1 %** is what `wrk` sees. A user who waits asks nothing meanwhile, so a pause touches fewer requests than it would with users who come at their own pace.
- **Memory** is that of all the processes of a server, shared pages counted once.
- **The answers are not the same size**: some servers add a date or their name to each. We leave the headers that each server sends by default.

</details>
