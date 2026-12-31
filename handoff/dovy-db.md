# Dovy-DB: speed of one-row writes

State of 31 December 2026, 12:55 Paris. The work stopped here at the owner's word. Everything needed is on GitHub: the branches below, and the tools in [dovy-db/](dovy-db/) beside this file.

## Goal

Match or beat PostgreSQL, fairly measured. The part still behind is saving one row at a time with prepared statements. This is for the version after 0.5.7.

The owner's rules for it:

- No speed bought with safety. A committed transaction stays on disk; crash, disk fault and cluster tests must still pass.
- Being slower because Dovy-DB does more is fine. Keep the check or guarantee, and write down what it costs and gives. Work on the other gaps.
- Search, hot counters, queues, cache and disk size must not get worse.
- Publish measured numbers, also where Dovy-DB loses. Never write "faster than PostgreSQL" without naming one-row inserts with prepared statements.
- Nothing is merged into `main` or released without the owner's word: 0.5.7 is not published yet, and this branch stands on it.

## Branches

| Branch | Commit | Stands on | What |
|---|---|---|---|
| `after-057-dovy-db-one-row-writes` | b062b8ccf | c36fd0c71, the web server lane's four commits, on c1ca1edb8, the last head of 0.5.7 | This work: three commits. Not reviewed |
| `dovy-db-tables-by-key` | e9e4b30ca | older: 1c41e5aba, v0.5.6 and later work | Tables whose rows are kept by their key, for much later. 0.5.6 and 0.5.7 can't read such tables. Not in the first branch |

Go on from `after-057-dovy-db-one-row-writes`. `dovy-db/tables-by-key.md` explains the second one; the packages of patches it names are not needed, except `dovy-db/answer-together.patch`.

## What is done

| Commit | What |
|---|---|
| 9916ac5e9 | Fewer hand-offs between threads when few clients ask. A carrier (a thread that runs tasks) looks for work up to 50 us before it sleeps, if the last wait was that short. A brief sync of the log runs where it is, not on another thread. A flush sorts keys by kind, by their first eight bytes, and only the kinds out of order |
| 93e5b8d3c | Locks held by many are lists of numbers. An insert begins its transaction once, not twice. The state of a sequence is read once for each change of the catalog |
| b062b8ccf | A sync stays in place only while nothing waits for it: when something waited, the next 64 go to another thread. A thread that ends a call lets go of the runtime's lock before it wakes a carrier |

Where in the code:

- `crates/dovy_runtime/src/fiber.rs`: the park loop (`spin_nanos`, `SPIN_NANOS`), `offload_sync`, `sync_took`, `SYNC_BRIEF`, `SYNCS_AWAY`, `io_main`
- `crates/dovy_runtime/src/fs.rs`: `SYNC` and `SYNC_DATA` go through `offload_sync`
- `db/core/src/memtable.dovy`: `placesInOrder`, `sorted`; `db/core/src/locks.dovy`: `Holder`
- `db/sql/src/insertion.dovy`: `insertIn`; `db/sql/src/upsert.dovy`: `writeByKey`; `db/sql/src/exec.dovy`: `countingOf`

Answers a second against 0.5.7, which is 1. pgbench, server on 2 cores, client on 2 others, middle of 7 to 9 rounds in turns, PostgreSQL 17:

| Statement | Clients | Prepared: now | Prepared: PostgreSQL | Plain text: now | Plain text: PostgreSQL |
|---|---|---|---|---|---|
| Insert of one row | 1 | 1.24 | 1.56 | 1.44 | 1.39 |
| | 4 | 1.15 | 1.23 | not measured | |
| | 16 | 1.18 | 1.38 | 1.12 | 1.02 |
| | 64 | 1.11 | 0.91 | 1.11 | 0.79 |
| Update by key | 1 | 1.45 | 1.46 | not measured | |
| | 16 | 1.02 | 0.94 | not measured | |
| Read by key | 1 | 1.58 | 1.38 | not measured | |
| | 16 | 1.03 | 0.55 | not measured | |

So prepared inserts are still behind with 1 client (about 1.25 times), 4 (1.07) and 16 (1.17). With 16 clients Dovy-DB uses 46 us of processor time an insert, PostgreSQL 57.

## Half done: exactly where it stopped

Loading many rows with one client measured 5 to 8% slower than 0.5.7 in short runs, search loading 5 to 7%, finished jobs 5 to 8%, counters 3%. Cache and the waiting time of a job are unchanged. It began with the first two commits (a build with only them, without the web lane's, shows it as well).

A profile of 8 loads each then showed no loss: 48,180 samples before, 46,691 now, and the same rows a second. So it is not known whether the loss is real. If it is, the first suspects are the lists of locks in `locks.dovy` (many keys for one statement) and `placesInOrder` in `memtable.dovy`.

## Tested, and not

Right, on Linux x64 with 4 cores, on the code of b062b8ccf:

- 19 packages of `db/`, 0 failed: core 170, sql 166, cluster 89, stress 29, search 29, server 22, replicate 19 and the small ones. The packages `jobs`, `node` and `compare` hold no tests of their own
- about 130 conformance programs in release builds: tasks, channels, locks, sockets, web, TLS, files, timers, signals
- hard stops while rows are saved: over 100, nothing confirmed lost; also in turns with 0.5.7 on the same files, and with the log cut inside its last records
- races of writers and readers on the same rows, 2 to 4 seeds each
- random statements beside PostgreSQL. One difference, which 0.5.7 has too: a `sum` above 64 bits is refused with 22003, PostgreSQL answers with a `numeric`
- a disk with syncs of 20 ms: reads beside it as fast as before, longest wait 4.5 ms
- an idle server uses no processor time

Not run: macOS, Windows, Arm; the rest of the conformance programs, and dev builds; web servers under load with the longer look for work (compare the web lane's figures before and after); more than two server cores.

## Next steps, in order

1. Settle the loss at loading, jobs and counters: `lt.sh 15 plain r0 w4`, then `jt.sh 6 queue counter`. Repair it if it is real.
2. Measure a web server with and without commit 9916ac5e9: 64 connections with small requests must not lose.
3. Review, then macOS, Windows and Arm, then the whole conformance suite.
4. 16 clients: one carrier does all the work, 93% busy, while the other core sleeps. See the dead ends first.
5. 1 client: the rest of the gap is the way through the engine's task and back (two switches) and the disk.
6. Many-row `insert ... on conflict do update`: 1.2 times behind.
7. The time from adding a job to its worker: 1.3 to 1.6 ms, PostgreSQL 1.2.
8. An upsert that names a key twice when no row had it: PostgreSQL refuses it (21000), Dovy-DB accepts it. Keep the ids the statement wrote in `Session.insert` (`db/sql/src/exec.dovy`) and refuse before the filter is looked at. It stops programs that work today, so the release notes must say it.
9. Reads that don't pass through the one task of the engine.

## Build and measure

The tools expect the folder `/tmp/w`, with the source tree in `/tmp/w/w57`:

```sh
mkdir -p /tmp/w/bin /tmp/dbf
cp -r handoff/dovy-db/* /tmp/w/
git worktree add /tmp/w/w57 origin/after-057-dovy-db-one-row-writes
cd /tmp/w/w57 && cargo build --release -p dovy_cli && cp target/release/dovy /tmp/w/bin/dovy-own
cd /tmp/w && bash bjo.sh w4 && bash wb.sh w4      # the server, as bin/w4, 4 to 6 minutes
```

The standard library and the runtime are inside the compiler, so build `dovy` first, then the server. Make `bin/r0` in the same way from c1ca1edb8, the head of 0.5.7: that is what every figure is compared with. Needed: `psql`, `pgbench`, Docker with `postgres:17`, Python 3, and `perf` for the profiles.

| Tool | What it does |
|---|---|
| `cmp.py -s ins -c 16 -r 9 -t 1 r0 w4 pg` | Servers side by side, measured in turns: the only figures to trust. `-s` is `ins`, `upd` or `key`; `-M simple` sends plain text |
| `lt.sh ROUNDS plain r0 w4` | Loading many rows. `load.py` reads documents from `/tmp/w/fiqa/corpus.jsonl` (the public FiQA set of BEIR, one JSON object a line with `_id` and `text`) |
| `jt.sh ROUNDS queue counter latency cache-durable` | Queues, counters, cache. Needs `bin/jobs_bench`, a release build of `bench/jobs` |
| `lp.sh BIN N` | Profile of N loads, into `lp-BIN.txt` |
| `prf.sh BIN ins 16`, then `kids.py FUNCTION` on `perf script` output | Profile of inserts, and what a function spends its time in |
| `cyc.sh BIN 16 0`, then `tline.py`, `idl.py` | System calls and switches over 50 ms, and how often cores stand idle while requests wait |
| `slow.sh BIN 2 20000 3` | A disk whose every third sync takes 20 ms. First `gcc -shared -fPIC -o slow.so slow.c -ldl` |
| `to.sh PACKAGE` | Tests of one package of `db/` |
| `fzz.sh BIN SEED 12 120` | Random statements beside PostgreSQL on port 5433, then races. First `docker run -d --name pgfz -p 5433:5432 -e POSTGRES_HOST_AUTH_METHOD=trust -e POSTGRES_INITDB_ARGS=--locale=C postgres:17` |
| `checks/killin.py BIN ROUNDS`, `killup.py`, `killboth.py A,B ROUNDS`, `tear.py OLD NEW ROUNDS SEED` | Hard stops, and what must still be there |
| `checks/race_in.py PORT SEED SECONDS`, `race_all.py`, `race_up.py`, `race_span.py` | Races. Run them after every change of how rows are written |

Conformance programs by the start of their names: `DOVY_CONFORMANCE_ONLY=fiber,sync,net cargo test --release -p dovy_cli --test conformance release_builds`. `DOVY_CONFORMANCE_SHARD=0/3` runs a third; three at once take about 11 minutes for 130 programs.

## Traps

- The machine varies by 20% and more from minute to minute. Only ratios from `cmp.py` count, never measured beside a build or a test. One release build at a time: two run out of memory.
- Stop leftover servers before a run. Two scripts on one port give false "relation does not exist" errors: `killin.py` uses 5441, as `cmp.py` does, `killboth.py` 5442, `tear.py` 5443, `killup.py` 5444.
- Remove PostgreSQL containers with `docker rm -v`, or their volumes fill the disk.
- A sync in place holds the carrier. With 4 clients that cost 15% until `SYNCS_AWAY` was added; don't remove it.
- A step inside a transaction must hold the locks of every key that others may write, until its answer (`txnHoldKeys`, `kvHoldRow`). `kvTryLock` is not enough.
- A whole number that overflows stops the engine's task, and with it the server's answers. Take care with spans near the greatest key (`numbersOf`, `ENDLESS`).
- From Linux 6.13 on, `fstat` before a write makes each `fdatasync` write the inode too.
- In Dovy: `then` is a keyword, names of helpers are unique in a package, an element of a list of values can't be changed in place. Don't run `fmt` over existing files.

## Dead ends: tried and measured in turns, no gain

- The log on a thread of its own: 5% better at 16 clients, 7% worse at 64
- Each answer sent at once instead of those that are ready together: slower
- A higher priority for the log's thread: slower
- Moving waiting requests to the other core sooner, waking an idle core when 2 to 4 wait, and giving it half of the requests that arrive together: 0.91 at 4 clients, 0.96 at 16. Hand-offs between cores cost more than they bring
- One carrier or three instead of two; a shorter wait for commits to gather
- The layout of the log: it is not what makes one-row writes wait
