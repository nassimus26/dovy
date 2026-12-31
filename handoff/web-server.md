# Web server and PostgreSQL driver: where the work stopped

Written 31 December 2026 for whoever goes on. Nothing outside this repository is needed. The tools named here are in `handoff/web-server/`.

## Goal

A request to Dovy's HTTP server, and a query through the `postgres` package, should cost no more than in Rust's actix-web, without giving up a check. The owner's rules: no cheating in benchmarks (no caching of a parsed head, for example); where Dovy is slower because it does more, that is fine: keep it and write down what it costs. A change in what the compilers write goes into both compilers. All of this is for the version after 0.5.7.

## Branches

| Branch | Head | Based on | State |
|---|---|---|---|
| `web-after-057` | aaefdebd0, 7 commits | c1ca1edb8, the last head of 0.5.7 | finished and tested, except the interpreter's suite (below); also joined in the private branch `speed-next`, with the other speed work |
| `build-at-once` | d4e0733be, 1 commit | c1ca1edb8 | NOT finished: see "Half done" |

## Done: `web-after-057`

| Commit | What |
|---|---|
| b593193cf | An idle core waits at its sockets itself; a request makes fewer and smaller objects |
| a37cc8d1a | One database query: a `Database` makes its parts when they are needed, a prepared statement keeps the start and the end of its message |
| 2f8c12e41 | Heads read eight bytes at a time; a request with a body goes the same short way as one without |
| c36fd0c71 | A router looks only at the routes whose start a path has |
| 958859f39 | The stable APIs name the hidden field of `http.Route` |
| d8d236d72 | TLS 1.3: records sealed and opened where their bytes are, with a key made ready once |
| aaefdebd0 | A fiber looks through the cycle collector's candidates from 64 on, not from 1,024 |

### Figures

Instructions a request (Cachegrind: exact, the same on every run). "Before" is 0.5.7.

| Request | Before | Now |
|---|---|---|
| Plain JSON, the benchmark's | 17,293 | 10,835 |
| One query | 36,715 | 32,777 (Rust 30,125) |
| Small JSON with a path parameter | 19,091 * | 18,163 |
| JSON with a browser's headers | 28,375 * | 19,447 |
| POST with a JSON body, read and sent back | 40,784 * | 23,417 |
| The last of 55 routes such as /orders/{id} | 45,037 ** | 18,735 |

\* measured after the first two commits, so 0.5.7 itself is above it. ** after the first three.

HTTPS (TLS 1.3, AES-128-GCM), against actix-web with rustls and AWS-LC, the same certificate:

| | 0.5.7 | Now | Rust |
|---|---|---|---|
| Small JSON, instructions a request | 48,475 | 18,909 | |
| 100 KB, instructions a request | 1,549,220 | 365,826, encryption 220,000 | |
| Small JSON, one core, a second | 68,900 | 127,900 | 102,400 |
| 100 KB, one core, a second | 7,770 | 20,400 | 15,800 |
| New connections, one core, a second | 1,330 | 1,400 | 580, it also sends session tickets, which we don't |

Two cores with HTTPS: three runs gave three orders. Don't quote any.

Memory of the plain server after 350,000 short connections: 107 MB before, 36 MB now.

Requests a second without TLS, in turns on one noisy machine, 0.5.7 = 1:

| | One core | Two cores |
|---|---|---|
| Plain JSON | 1.16 (Rust 1.27; 1.08 against 1.07 in an earlier run) | 1.25 (Rust 1.29) |
| Plain JSON, asked with a browser's User-Agent | 1.17 (Rust 1.21) | |
| One query | 1.26 (Rust 1.03) | 1.18 (Rust 0.94) |
| 20 queries | 1.02 (Rust 0.56) | |
| Updates | 1.02 (Rust 0.74) | |

Medians of 6 to 8 short runs; the quarters around them lie up to 0.15 away. Say "close to Rust on JSON, level or ahead with a database", no more. More than two cores were never measured.

### What we keep though it costs (nas, 31 December: fine if it does more)

- One pool of connections for all cores; the Rust program has one for each thread. Ours serves any request on any core, and a slow query holds back nobody. It costs shared counts: 60 atomic instructions a JSON request.
- Every head is read again, also when equal to the last one ("do not cheat").
- Limits of head and body, a length said twice, tokens in names, line breaks in answers, a failure in a handler answered with 500, a request's own scope, requests under way counted for a clean stop.

### What changed in TLS

- Before, each record was copied six to eleven times, its key set up anew, and each record of 16 KB was a system call of its own. Now the runtime keeps the AWS-LC key of each direction (`crypto.__RecordKey`, operations 90 to 93 in crypto.rs), seals up to four records in one call from the bytes of the answer, and opens from the buffer they were read into.
- The rules are the same: the number of each record used once, the type inside the record, the header authenticated, a record in the clear refused once the handshake is over, limits of size, `close_notify`, `isCutShort`, key updates both ways.
- The key's number in Dovy is an address in the runtime: `__RecordKey` keeps it to itself and drops it when its last reference goes. Look at that first in a review.
- TLS 1.2 (as a client only) keeps its old way, less one copy.

### Tests

Linux x64, 4 cores, 31 December. Run on the draft, whose code is that of the bundle; the site and the release notes alone differ.

| What | Result |
|---|---|
| First two commits: every conformance program (12 parts, dev builds), release builds of the http, net, tls, websocket and grpc programs, PostgreSQL 16 with a server, database drivers, recordings, hot reload, monitor, stack overflow, TLS 1.2, both compilers beside each other (MIR and LLVM IR) | right |
| All four: conformance programs of the network, security, web, gRPC, sql, scopes; the same in release builds; PostgreSQL; WebAssembly, WASI, web, monitor, OpenAPI, stable APIs, headers | right |
| New programs: `http_plain_body` (bodies whole, in pieces, several at once, false lengths; an odd byte at each place of a name and of a value), `http_routes` (24 patterns against 151 paths, beside a plain reading of the rule) | right, and as 0.5.7 answers |
| 13,500 connections with random requests, broken ones too, cut at random places, to 0.5.7 with the first two commits and to this | every answer the same, byte for byte |
| 60 network programs, 12 at once on 4 cores, a third with the leak check | 1,317 runs, none wrong |
| Broker: three nodes lost for good and replaced under load | 313,880 records, none lost, twice or out of order |
| Dovy-DB: the same | 14,357 rows, none missing on any node |
| Packages: db/server 22, db/cluster 89, stream/broker 72 | right |
| Idle server, with and without an open connection | 0 ms of CPU in 5 s |
| macOS arm64, Windows x64, Android, FreeBSD | compiles, not run |

For the last three commits:

| What | Result |
|---|---|
| Programs of http, tls, quic, crypto, mail, dns, s3, web, gRPC, websocket, mutual TLS; the same in release builds; TLS 1.2 against OpenSSL; recorded runs; bill of materials; PostgreSQL; both compilers beside each other | right |
| 2,000 TLS connections with random and broken requests to the server before and after | every answer the same |
| OpenSSL as client: a key update in the middle, uploads of random bytes | right |
| 68 network programs, TLS, HTTP/2 and HTTP/3 with them, 12 at once | 2,245 runs, none wrong |
| macOS arm64, Windows x64, Android, FreeBSD | compiles, not run |

On the last head, aaefdebd0: all conformance programs in dev builds (12 parts), http, tls, cycle, leak, class and weak programs in release builds, stable APIs, monitor, hot reload, stack overflow, recorded runs and orders, PostgreSQL, TLS 1.2: right. The programs run by the interpreter (`interp`), on 2ad5ff34a, were stopped by hand at task_drop_moves.dovy, two hours in: no result.

### Look at this first in a review

- crates/dovy_runtime/src/fiber.rs: `may_watch`, `watch_sockets`, `WATCHER` (guarded by `LOCK`), `POLLER_SLEEPS`, `POLLER_SLOW`: who wakes a carrier that sleeps in epoll.
- crates/dovy_runtime/src/crypto.rs, operations 90 to 93: a key is an address in the runtime, kept by `crypto.__RecordKey`.
- crates/dovy_runtime/src/cycles.rs: `PURGE_FIRST`, `State.look`.
- Never run on macOS, Windows or Arm.

## Half done: `build-at-once`

The fault, in 0.5.7 too: several `dovy build` of one project at the same moment write the same `target/dev/NAME.o`; the link of one can read the half-written file of the other ("undefined reference to main", "file too short"). It also makes the tests in `crates/dovy_cli/tests/monitor.rs` fail now and then.

The repair, written in both compilers: a lock file in the build directory.
- `crates/dovy_cli/src/cachelock.rs`: `objects(dir, name)` is taken in `emit_object` (main.rs) once the code is made and before the first object is written, and held until it is linked; `bindings(dir, texts)` is held while the bindings of C, C++, Go and Rust are made (project.rs, rustbridge.rs).
- `compiler/src/driver/cachelock.dovy`: `objectsLocked`, `bindingsLocked`; used in build.dovy (`linkWritten` is new), project.dovy, rustbridge.dovy.

Tried by hand only:
- Compiler in Rust: 48 builds, three at once (`race.sh`), none failed; before, 5 of 48 did (24 with each of two versions).
- Compiler in Dovy: 18 release builds of a small program, none failed, but the old one didn't fail there either, so this proves nothing yet.

Missing: every test suite, a test of its own, and a trial on Windows, where `fs.File.lock` and Rust's `File::lock` are other system calls. Not covered: files that programs in ONE directory, with different names, share in `.dovy-build` once the bindings are made.

## Next steps, in order

1. `build-at-once`: add a test (three builds of one project at once, in each compiler), then run the tests build, cache, hot_reload, monitor, java, web, pgo, sbom, emitted, wasi, and selfhost, selfhost_llvm, selfhost_lower, selfhost_test, selfhost_unit, selfhost_rust, selfhost_go, selfhost_wasm, selfhost_java, selfhost_python. Then join it.
2. The interpreter's suite for `web-after-057`: `cargo test --release -p dovy_cli --test interp`. It takes over two hours. It was stopped, without a result, in `task_drop_moves.dovy`, which had run over 8 minutes; 0.5.7's own interpreter didn't finish that program within 100 seconds either, so it may only be slow. Find that out first.
3. Plain JSON against Rust (1.16 against 1.27 on one core). A JSON request has about 60 atomic instructions: counts of objects that several cores may share. Find them with `cgi.sh`, then `lk.py`; remove those nobody else can hold. Nothing of this is begun.
4. HTTPS with small answers on several cores: figures contradict each other from run to run. It needs a quiet machine.
5. Smaller: `encodeResponse` copies a large body once; answers to POST could go through `writeResponse`; in the MySQL driver, a misspelled `sslmode` as an error and the check of data that comes before TLS.

## How to build and measure

- `cargo build --release -p dovy_cli --bin dovy` (2 to 5 minutes). The standard library, prelude and runtime are inside the program: build again after a change in std/.
- Release builds of Dovy programs use clang; the figures are with clang 23 (18 is slower).
- Programs: `programs/real` (plain HTTP, realistic requests), `programs/tls`, `programs/echo`, `programs/echotls` (for comparing answers), `programs/many` (55 routes), `programs/webrust` and `programs/webtls` (the servers in Rust). `webtls` reads the test certificate from /tmp/webtls/keys: copy `test-keys.txt` there. It is the public test certificate of the conformance suite. The JSON and database program is bench/web/dovy, with PostgreSQL on port 15433 and bench/web/world.sql.
- `rcg.py BIN small|head|param|post`: instructions a request, by function (valgrind). `rct.py BIN small|big`: over TLS. Exact, so use these first.
- `CORES=0 python3 p.py /json 8 old=BIN new=BIN rust=BIN` (needs wrk): speed, in turns; `ps.py` for HTTPS. For two cores: `CORES=0,1 WC=2,3 WT=2`.
- `diff.py`, `difftls.py PORT PORT N SEED`: random and broken requests to an old and a new server, answers compared.
- `loop.py DIR SECONDS WORKERS`: conformance programs under load, built as DIR/NAME.bin; names in `load-programs.txt`.
- The scripts name folders of the machine they were written on (/home/user/..., /tmp/real.py, /tmp/realtls.py, /tmp/cgc.py, which `cgi.sh` writes itself, /tmp/tw/all): change those first.
- Tests: `cargo test --release -p dovy_cli --test conformance`, in parts with `DOVY_CONFORMANCE_SHARD=i/12`, chosen by `DOVY_CONFORMANCE_ONLY=http,tls`. After a change of a public type in std: `cargo test --release -p dovy_cli --bin dovy stable_apis`.

## Traps

- Don't edit std/ or compiler/ of a checkout while its suite runs: the tests read them.
- Each carrier thread has its own epoll; the fibers of a connection can move between carriers.
- Any use of a method of a `shared class` with a `var` wakes the fibers that wait at that object, a getter too.
- `for r in list` copies each value: read a field by index first when values are large.
- wrk on one core ends near 190,000 requests a second: give it two cores when the server has two.
- Short instruction counts mislead when memory is tidied later: the earlier purge looked 550 instructions dearer over 150 requests a connection, and cost nothing over 3,000.
- The benchmark program must say `Pool(size = 4, pipelining = 32)`; the `postgres` package needs version 0.3.0.

## Dead ends and things left on purpose

- Keeping the parsed head of equal requests: would be cheating.
- One pool of database connections for each core: faster, but then a slow query holds back others.
- A first purge at powers of two in the cycle collector: looks through the same survivors again and again.
