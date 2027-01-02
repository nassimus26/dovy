# 17. Standard library

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**. It lists what ships with the language and the shape of the most used APIs. Full signatures are written with the implementation.

## 17.1 Principles

- **Batteries for services.** A web service with a database, JSON and logging needs no third-party package.
- **One way.** One HTTP client, one JSON library, one test framework, one logging API.
- **Fibers everywhere.** Every blocking API parks the fiber. There are no callback or future-based variants.
- **Small core, versioned extras.** `core` changes only with the language. Larger modules (`http`, `sql`, `tensor`, `gpu`, `ml`) are versioned packages maintained with it.

## 17.2 Modules

| Module | Contents |
|---|---|
| `core` (prelude) | Primitives, `String`, `List`, `Map`, `Set`, `Range`, `Result`, `Error`, core traits, `print` (lines printed by several tasks at once stay whole, `print_lines`), `printError` (to standard error), `require`, `fail` |
| `collections` | `Deque`, `SortedMap`, `SortedSet`, `PriorityQueue`, `LinkedList`, `Pool`, `BitSet`, `SmallList`, `MultiMap`, persistent collections, `Seq` operators, `Broadcast`, `Signal`; [chapter 28](28-collections-and-streams.md) |
| `text` | `StringBuilder`, `Regex`, Unicode, formatting, encodings |
| `math` | Functions, constants, `BigInt`, `Decimal`, `Rational`, `Complex`, `random`, `simd` (portable vectors, stable from the first release), `diff` (automatic differentiation) |
| `time` | `Instant`, `Duration`, `Date`, `Time`, `DateTime`, `ZonedDateTime`, `TimeZone`, formatting |
| `io` | `Reader`, `Writer`, buffering, `stdin`, `stdout`, `stderr` |
| `fs` | `Path` (a path taken apart and put together by its text: `dir / "app.toml"`, `name`, `stem`, `extension`, `parent`, `normalized()`; the functions take `path.text`), `File`, symbolic links and permission bits, the standard streams as files (`fs.stdin()`, `fs.stdout()`, `fs.stderr()`), directories, `walk` over a tree, watching, temporary files, positional and direct I/O, durability (17.10) |
| `net` | TCP, UDP, Unix sockets; DNS with record queries (`net.dns`); TLS 1.3 and 1.2 with session inspection and X.509 validation (`net.tls`); QUIC (`net.quic`) (17.11). Each is a package of its own, compiled only when imported |
| `http` | Client, server, routing, middleware, HTTP/1.1, HTTP/2 and HTTP/3, WebSocket, server-sent events |
| `json`, `toml`, `yaml`, `csv`, `xml` | Parsing and writing; `@Derive` support |
| `sql`, `data` | The vendor-neutral database APIs: `sql.Database` and the `sql.Driver` trait, queries, transactions, row mapping, migrations, the database in memory; `data`'s repository traits shared by every kind of store (24.6). The drivers of other vendors' databases are not in the standard library: see below |
| `sync` | `Channel`, `Lock`, `Mutex`, `RwLock`, `Condition`, `Semaphore`, `Atomic`, `Once`, `Latch`, `Barrier`, `Promise`, `Counter`, `AtomicArray`, the thread-safe collections (`ConcurrentMap`, `ConcurrentSet`, `ConcurrentSortedMap`, `ConcurrentSortedSet`, `CopyOnWriteList`, `CopyOnWriteSet`, `ConcurrentQueue`, `SpscQueue`, `ConcurrentDeque`, `WorkStealingDeque`, `ConcurrentPriorityQueue`), `Thread`, `TaskScope`, `Supervisor` |
| `cluster` | Nodes, membership, `Remote<T>`, remote tasks and channels, placement, sharded objects, `Replicated`, leases and leaders (`cluster.consensus`), distributed datasets, the simulated cluster for tests; [chapter 29](29-distributed-execution.md) |
| `crypto` | Hashes, HMAC, key derivation, AEAD ciphers, signatures, key exchange, post-quantum ML-KEM and ML-DSA, secure random, password hashing, X.509 parsing and validation as separate steps, the algorithm registry `crypto.algorithms`, key stores (17.11); `crypto.records.RecordCipher` seals records before they are sent to a broker or a store (a key per record by HKDF, AES-256-GCM or ChaCha20-Poly1305, named keys that rotate) |
| `encoding` | Base64, hex, URL, Dovy's binary format (`encoding.binary`, 29.3), ASN.1 DER (`encoding.der`) |
| `compress` | gzip, zstd, brotli: DEFLATE, gzip, zlib and Zstandard read and written in memory (Zstandard frames with their XXH64 content checksum, written and checked; `ZstdWriter` writes many and keeps its tables between them; `xxh64`), Brotli read and written (`compress.brotli`, `decode` and `encode`), zip archives read and written (`compress.zip`, [17.13](#1713-archives)) |
| `archive` | tar archives read, written and unpacked in memory and onto disk, with no external program ([17.13](#1713-archives)) |
| `image`, `audio`, `video` | PNG and baseline JPEG read, PNG written, resizing; WAV and FLAC read and written, resampling, the short-time Fourier transform and mel spectrograms; video frames and sound through ffmpeg ([17.14](#1714-images-sound-and-video)) |
| `log` | Structured logging with levels and context |
| `metrics`, `trace`, `otel` | Counters, histograms, spans; `otel` sends them, with `log`'s records, to an OpenTelemetry collector |
| `os` | Environment, the directory for temporary files (`os.tempDir()`: `TMPDIR`, or `TEMP` on Windows), the working directory (`os.currentDir()`), arguments, the target the program was built for (`os.target()`), the number of processors (`os.cpuCount()`), running programs ([17.12](#1712-running-programs)), signals |
| `memory` | `Budget`, aligned and huge-page buffers, allocator statistics (17.10) |
| `runtime` | `runtime.stats()`: the runtime's counters as one value (memory, cycle collector, fibers, scheduler, locks, I/O, process, build); [20.10](20-debugging.md#2010-runtime-metrics-and-monitoring) |
| `diagnostics` | `serve` and `bind`: lets `dovy monitor --remote` and `dovy profile --remote` read the program from another machine, with a token or certificates; [20.6](20-debugging.md#206-runtime-inspection) |
| `perf` | What a block costs, for tests and benchmarks: `measure`, `measureEach`, `consume`, `costOf`, `assertNoAllocation`, `assertMaxAllocations`, `memoryDelta`, `profile`, and the checks `allocatesNothing` and `allocatesAtMost` of `assertThat { }`; [19.14](19-testing.md#1914-performance-and-profiling-tests) |
| `test` | Assertions, fixtures, mocks, property testing, benchmarks |
| `cli` | Argument parsing with `@Derive(Args)` |
| `term` | Colours, tables, progress bars, prompts, terminal size |
| `validation` | Constraints, `Constraint<T>` for your own, `Check<T>` for rules that need a database or a service, groups and `ValidationErrors` with codes and translated messages; [chapter 24](24-conveniences.md#241-validation) |
| `config` | Typed configuration from files, environment and arguments; [chapter 24](24-conveniences.md#243-configuration) |
| `web` | `@Controller` classes served through `http.Router`, typed HTTP clients; [chapter 24](24-conveniences.md#245-http-endpoints-and-clients) |
| `inject` | `@Component`, `@Provides`, `wire`; [chapter 24](24-conveniences.md#244-dependency-injection) |
| `cache`, `schedule`, `resilience` | `@Cached`, `@Every`, `@Cron`, `@Retry`, `@Timeout`, `@CircuitBreaker`, `@RateLimit`; [chapter 24](24-conveniences.md#247-caching-scheduling-and-resilience) |
| `events` | In-process events with `@On`; [chapter 24](24-conveniences.md#249-events) |
| `grpc` | gRPC clients and servers, generated from `import dovy.format.proto`; [chapter 24](24-conveniences.md#grpc) |
| `graphql` | GraphQL servers with the schema derived from Dovy types, subscriptions over WebSocket, typed clients checked against a schema; [chapter 24](24-conveniences.md#graphql) |
| `mail` | SMTP sending, MIME messages. An address with a line break, `<` or `>` is an error; a line break in a header becomes a space; each answer of the server has a time limit (`Smtp.timeout`, 5 minutes) |
| `objectstore` | Objects in S3 and the services that speak its protocol: put, get, list and delete, requests signed with AWS Signature Version 4 |
| `parquet` | Apache Parquet files read and written in memory: columns, groups (structs), lists and maps nested to any depth (through their definition and repetition levels), the dictionary, delta and byte-stream-split encodings, data pages of versions 1 and 2, Snappy, gzip and zstd; rows as values by field name (`parquet.decode<T>`, `parquet.encode`) |
| `avro` | Apache Avro: the schema of any type by reflection (`avro.schemaOf<T>`), its values written and read directly (`avro.encode`, `avro.decode<T>`), schemas read from JSON, data of any shape as `AvroValue`, a reader's schema resolved against the writer's (`avro.decodeAs<T>`: fields by name or alias, defaults, promoted numbers), canonical form and fingerprint, the single-object encoding; messages framed with a schema id for Kafka (`avro.serialize`, `avro.deserialize<T>`) through `avro.registry.SchemaRegistry`, a client of the Confluent Schema Registry API. Not yet: logical types (read as the types under them), object container files |
| `browser` | The page of a `wasm32-web` program: its JavaScript values and functions, promises, events, modules and `fetch`; [chapter 23](23-targets-and-execution.md#235-webassembly) |
| `uuid` | UUID versions 4 and 7, parsing and formatting |
| `i18n` | Message catalogues, plural rules, locale-aware formatting of numbers, dates and money |
| `template` | Compiled, type-checked text and HTML templates |
| `tensor` | N-dimensional arrays on CPU and GPU, fusion, linear algebra; [27.6](27-performance.md#276-tensors) |
| `gpu` | Devices, `@Kernel`, memory, streams, collectives, bindings to vendor GPU libraries; [27.7](27-performance.md#277-gpu-programming) |
| `ml` | Layers, losses, optimizers, data loading, mixed precision, distributed training, safetensors and ONNX; [27.8](27-performance.md#278-automatic-differentiation) |
| `learn` | Classical machine learning for scikit-learn users, written in Dovy over `tensor`: `Estimator` and `Transformer`, `Pipeline`, linear, ridge and logistic regression, decision trees, random forests, k-means, scalers and encoders, metrics, train/test splits and cross-validation; [15.10](15-interop.md#1510-native-dovy-libraries-first) |
| `ffi`, `python` | `Ptr`, C types; `python`, CPython embedded (15.3) |
| `compat.java`, `compat.py`, `compat.php` | Types for migrated code |

**The root `dovy`.** Every package Dovy publishes has one official name, under the root `dovy`: the standard library, the packages of the repository and the products. This is the name the documentation and the books write.

| What | Official name | Examples |
|---|---|---|
| A package of the standard library | `dovy.` and its name | `dovy.fs`, `dovy.http`, `dovy.time`, `dovy.net.tls`, `dovy.collections` |
| A package that belongs to a group (below) | `dovy.`, the group, its name there | `dovy.format.json`, `dovy.observe.log`, `dovy.interop.go`, `dovy.ai.tensor`, `dovy.media.image` |
| The caching library, `cache` | `dovy.caching` | `dovy.cache` is Dovy-Cache |
| A package or a database driver | `dovy.` and its name | `dovy.postgres`, `dovy.sqlite`, `dovy.validators`, `dovy.kafka`, `dovy.security.ldap` (`security_ldap`) |
| Dovy-DB | `dovy.db` and its parts | `dovy.db` (`dovydb`), `dovy.db.sql` (`dovydb_sql`), `dovy.db.flow`, `dovy.db.vectors` |
| Dovy-Cache | `dovy.cache` and its parts | `dovy.cache` (`dovycache`), `dovy.cache.flow`, `dovy.cache.jobs` |
| Dovy-Broker | `dovy.broker` | the package `dovystream` |
| Dovy-Flow | `dovy.flow` and its parts | `dovy.flow` (`dovyflow`), `dovy.flow.web`, `dovy.flow.studio` |
| Dovy-UI | `dovy.ui` and its parts | `dovy.ui`, `dovy.ui.shell` (`uishell`), `dovy.ui.metal`, `dovy.ui.web` |
| Dovy-3D | `dovy.three` and its parts | `dovy.three` (`dovy3d`), `dovy.three.ui` (`dovy3dui`) |

- `import dovy.format.json` then `json.encode<T>(x)`: the package's own name qualifies its members, the name the table gives in parentheses where it differs. `import dovy.db.sql` gives `dovydb_sql.`, `import dovy.flow` gives `dovyflow.`, `import dovy.caching` gives `cache.`, and `import dovy.db.sql as s` gives `s.`. A short word such as `db`, `flow` or `cache` thus stays free for the program's own variables. `import dovy.time.{Instant}` and `import dovy.math.*` work as they do without the root.
- The root adds no package and no dependency: `dovy.postgres` is the dependency `postgres` of `dovy.toml`, which is still written there under its own name, and a part of a product is the package whose name joins the two (`dovy.db.sql` is `dovydb_sql`, `dovy.ui.shell` is `uishell`) when the project depends on it.
- Only the standard library and the packages Dovy publishes have a name under the root: `dovy.orders` for a project's own package, or for another publisher's, is an error that names the import to write. A part is joined to its product's name only for the products, `security` and `keystore`, so a dependency named `format_json` never stands for `dovy.format.json`.
- `dovy.cache` is Dovy-Cache, while the short name `cache` is the caching library: a program that moves to the root writes `dovy.caching`. Where the project does not depend on Dovy-Cache, `import dovy.cache` is an error that says so.
- The names without the root (`json`, `format.json`, `dovydb_sql` after `import`) go on working and give the same declarations: nothing written for them changes.
- A project's own package named `dovy` comes first, as for every module of the standard library (12.2): its imports are then read as written.

**Status:** implemented in both compilers (`run/std_root.dovy`, `errors/std_root.dovy`). The language servers propose the official names, and complete a path written without the root all the same: `import dovy.` gives the packages and the groups, `import dovy.format.` the packages of the group. A package of the project, or of another publisher, is proposed by its own name. `dovy migrate` writes the official names, and keeps the name the code uses where the two differ (`import dovy.interop.go as golang`).

**Groups.** Packages that belong together also have a name under their group, so that a program can say where a package sits among the others. Both names give the same declarations, a program may use either or both, and the short names stay: nothing written for them changes.

| Group | Packages | Under the group |
|---|---|---|
| `format` | `json`, `yaml`, `toml`, `xml`, `csv`, `avro` (and `avro.registry`), `proto`, `parquet` | `format.json`, `format.yaml`, ... |
| `interop` | `golang`, `python` (and its packages, `python.numpy` to `python.opencv`), `rustbridge`, `cppbridge`, `javalib` | `interop.go`, `interop.python`, `interop.python.numpy`, `interop.rust`, `interop.cpp`, `interop.java` |
| `observe` | `log`, `metrics` (and `metrics.push`), `trace`, `otel`, `perf`, `diagnostics` | `observe.log`, `observe.metrics`, ... |
| `ai` | `ml` (and `ml.cluster`, `ml.device`), `learn`, `tensor`, `gpu` (and `gpu.tensor`) | `ai.ml`, `ai.learn`, `ai.tensor`, `ai.gpu`, ... |
| `media` | `image`, `audio`, `video` | `media.image`, `media.audio`, `media.video` |

- `import dovy.format.json` then `json.encode<T>(x)`: as with any package, the last part of the name qualifies its members. `import dovy.format.json.{encode}` and `import dovy.format.yaml as y` work as they do for `json` and `yaml`.
- A group is not a package: `import dovy.format` is an error, and `import dovy.format.*` brings nothing in.
- A package under its group is the package itself under a second name, a file that holds `pub import dovy.format.json.*`: a type is the same type by both names, and only the packages a program imports are compiled.
- A project's own package or dependency named like a group comes first, as for every module of the standard library (12.2).
- The other packages are each a domain of their own and have one name: `collections`, `text`, `math`, `time`, `fs`, `os`, `net`, `http`, `sql`, `crypto`, `security`, `sync` and the rest of the table above.

**Database drivers live outside the standard library.** The standard library holds what every program may need and what Dovy defines itself; a driver for one vendor's database is neither, and it follows that vendor's releases rather than Dovy's. The drivers are packages of the repository's `db-drivers` group, each a dependency like any other (12.4), and each implementing the neutral API of the standard library, so a program written against `sql.Database` or `data.Crud` changes database by changing a dependency:

| Package | Directory | Contents |
|---|---|---|
| `postgres` | `src/packages/drivers/postgres` | PostgreSQL over its wire protocol, a `sql.Driver` |
| `mysql` | `src/packages/drivers/mysql` | MySQL and MariaDB over their protocol, a `sql.Driver` |
| `sqlite` | `src/packages/drivers/sqlite` | SQLite through the system's library (a `[c-dependencies]` entry), a `sql.Driver` |
| `mongo`, `mongo.docs` | `src/packages/drivers/mongo` | MongoDB over its wire protocol; `mongo.docs` holds the document repositories of 24.6 |

Dovy's own database, Dovy-DB, is a module of its own (`products/db/`) for the same reason.

**Status (`net`).** TCP, UDP, Unix sockets and name resolution are written in Dovy under `src/std/net/`.

- `TcpStream.connect`, `connectUnix`, `TcpListener.bind`, `bindUnix`, `UdpSocket`, `net.resolve`, no-delay, keep-alive and `shutdownWrite`.
- `NetError` has portable kinds and `isTransient`.
- One fiber can read while another writes. Closing a socket wakes the fibers waiting on it.
- A blocking call parks only its fiber. One poller thread waits on kqueue (macOS, FreeBSD), epoll (Linux, Android) or `WSAPoll` (Windows).
- `timeout` and cancellation stop a fiber waiting on a socket.

Not yet: I/O completion ports on Windows, `io_uring`, reading into a caller's buffer without a copy (17.10) and `Seq` of chunks (28.6).

## 17.3 Collections

| Type | Notes |
|---|---|
| `List<T>`, `SmallList<T, N>` | Growable array. Value semantics, copy-on-write |
| `Map<K, V>`, `MultiMap<K, V>` | Hash map that keeps insertion order |
| `Set<T>` | Hash set that keeps insertion order |
| `Deque<T>`, `PriorityQueue<T>`, `LinkedList<T>`, `BitSet` | |
| `SortedMap<K, V>`, `SortedSet<T>` | B-trees ordered by key, with range queries |
| `PersistentList<T>`, `PersistentMap<K, V>`, `PersistentSet<T>` | Many versions sharing structure |
| `ConcurrentMap<K, V>`, `ConcurrentSet<T>`, `ConcurrentSortedMap<K, V>`, `ConcurrentSortedSet<T>`, `CopyOnWriteList<T>`, `CopyOnWriteSet<T>`, `ConcurrentQueue<T>`, `SpscQueue<T>`, `ConcurrentDeque<T>`, `WorkStealingDeque<T>`, `ConcurrentPriorityQueue<T>` | Thread-safe: changed by many fibers and threads at once with no lock around them; in `sync` ([28.4](28-collections-and-streams.md#284-thread-safe-collections)) |
| `Seq<T>`, `ParSeq<T>`, `Broadcast<T>`, `Signal<T>` | Lazy, parallel and push-based streams |

How each type is built, the cost of every operation, fusion of pipelines and the streaming API are specified in [chapter 28](28-collections-and-streams.md).

**Status:** `List`, `Map` and `Set` are in the prelude; the other collections of 28.3 are in the `collections` package and the thread-safe ones and atomics in the `sync` package, both written in Dovy under `src/std/`. What each has, and what is still to come, is in the status of [28.3](28-collections-and-streams.md#283-the-collections) and [28.4](28-collections-and-streams.md#284-thread-safe-collections).

Common operations, available on every `Iterable`:

| Group | Methods |
|---|---|
| Transform | `map`, `flatMap`, `filter`, `filterNot`, `mapNotNull`, `zip`, `indexed`, `chunked`, `windowed` |
| Reduce | `fold`, `reduce`, `sum`, `sumOf`, `countWhere`, `min`, `max`, `minBy`, `maxBy`, `average`, `join` |
| Search | `first`, `last`, `find`, `any`, `all`, `none`, `contains`, `indexOf`; on a sorted list, by halving: `binarySearch` (the index of the first equal element, or `null`) and `lowerBound` (the first index whose element does not come before the one given, where `insert` keeps the list sorted) |
| Order | `sorted`, `sortedBy`, `sortedDescending`, `reversed`, `shuffled` |
| Slice | `take`, `drop`, `takeWhile`, `dropWhile`, `distinct`, `distinctBy` |
| Group | `groupBy`, `partition`, `associate`, `associateBy`, `countBy` |
| Convert | `toList`, `toSet`, `toMap`, `lazy`, `parallel` |

`sumOf` adds `Int`s: `orders.sumOf { it.quantity }`. A sum of floats is `map` then `sum`, which adds them in order (`List<f64>.sum()`): `orders.map { it.price }.sum()`; the chain is one loop, with no list in between (28.5).

`results.collect()` turns a `List<Result<T, E>>` into a `Result<List<T>, E>` that holds the first error, and `results.partitionResults()` returns the successes and the errors separately.

Methods that return an element return `T?` when the collection may be empty: `list.first`, `list.max()`, `list.find { ... }`.

Properties are O(1) and have no effects; anything else is a method ([4.4](04-type-members.md#44-properties)). So `count` is a property of every `Collection` (28.2), and a `Seq` has none, because counting it runs it to the end and consumes it: `seq.countAll()` says so. `countWhere { ... }` counts matching elements on any `Iterable`.

In-place operations on a `var` collection: `add`, `addAll`, `insert`, `remove`, `removeAt`, `removeWhere`, `clear`, `sort`, `sortBy`, `reverse`. A sort whose comparison or key changes the list being sorted fails, and the list stays as it was changed (`run/sort_changed.dovy`).

**Comparing two values.** `min(a, b)` and `max(a, b)` take any `Ord` and return `a` when the two are equal; `clamp(x, low, high)` brings `x` into `low...high` and fails when `low > high`. On numbers each is a compare and a conditional move, with no branch, so they cost nothing in a hot loop. More than two values: `min(a, min(b, c))`; a collection: `list.min()`. Taken from Zig's `@min`, Rust's `Ord::min` and Kotlin's `minOf` and `coerceIn` (survey in `docs/research/language-survey.md`).

## 17.4 Strings

`byteCount`, `charCount()`, `graphemeCount()`, `isEmpty`, `isBlank`, `upper`, `lower`, `trim`, `split`, `lines`, `chars`, `graphemes`, `bytes`, `contains`, `startsWith`, `endsWith`, `indexOf`, `indexOfAny`, `find`, `replace`, `take`, `drop`, `padStart`, `padEnd`, `repeat`, `reversed`, `normalized`, `equalsIgnoringCase`, `toInt`, `toFloat`, `toDecimal`, `matches(regex)`. Lengths always name their unit, and slicing takes the `StrIndex` positions that searching returns ([2.3](02-types.md#23-strings)).

`s.byteAt(i)` reads one byte of the UTF-8 encoding without copying the string.

`s.chars()` is a cursor over the characters: `toList()`, `indexed()` (each with its position counted in characters), `take(n)` (a list of the next `n`) and `drop(n)` (the cursor past them).

A `Char` answers the Unicode properties of its code point from the tables of the Unicode version the toolchain carries (`unicodeVersion()`): `isLetter` (General_Category `L`), `isNumeric` (`N`, so `'٣'` and `'½'` too), `isAlphanumeric`, `isUpperCase` (`Lu`), `isLowerCase` (`Ll`), `isWhitespace`, `generalCategory` (the two-letter abbreviation, `"Lu"`, `"Nd"`, `"Cn"` for an unassigned code point) and `combiningClass` (the Canonical_Combining_Class). `isDigit` is ASCII `0` to `9` only (`run/char_unicode.dovy`).

`a.editDistance(b)` is the Levenshtein distance in characters: the fewest insertions, deletions and substitutions that turn `a` into `b`. It is what "did you mean" suggestions and fuzzy search call. ASCII strings use the bit-parallel algorithm of Myers and Hyyrö, 64 cells of the table per word operation. Other strings use the two-row Wagner-Fischer algorithm.

Searching reads sixteen bytes at a time (SSE2 on x86-64, NEON on Arm). This holds for `indexOf`, `contains`, `split`, `s.indexOfAny(chars)`, `Bytes.indexOf(byte)` and `Bytes.indexOfAny(set)`. A text is read about once whatever the needle.

`upper` and `lower` follow the Unicode case mappings, special cases included. Text that is ASCII takes a short way: it is returned as it is when it already has that case, and is mapped eight bytes at a time otherwise, with the same result as the tables give.

`split(separator)` gives the pieces between each separator, each search starting after the last one found, so `"a,,b".split(",")` is `["a", "", "b"]` and a text without the separator is its only piece. It counts the pieces first, makes its list once and puts each piece in it as it is made; a one-byte separator is looked for eight bytes of the text at a time (`run/split_pieces.dovy`).

`toInt`, `toFloat` and `toDecimal` accept exactly one syntax, the one Dovy literals use, and never depend on the locale; parsing text written for people is `i18n.parseNumber(text, locale)`.

`Regex` literals are checked at compile time: `Regex(r"\d{4}-\d{2}")` with an invalid pattern is a build error.

- **Syntax and time.** Patterns use the RE2 syntax: literals, `.`, classes `[a-z]`, `[^...]` and `[[:alpha:]]`, `\d`, `\w`, `\s` and their negations (ASCII, as in RE2), `*`, `+`, `?`, `{n}`, `{n,}`, `{n,m}` (at most 1000) and their lazy forms with `?`, groups `(...)`, `(?:...)`, `(?<name>...)` and `(?P<name>...)`, `|`, the anchors `^`, `$`, `\A`, `\z`, `\b` and `\B`, the flags `(?i)`, `(?m)` and `(?s)`, alone or as `(?i:...)`, and the escapes `\t`, `\n`, `\x41` and `\u{1F600}`, and the Unicode classes `\p{L}`, `\pL`, `\p{Lu}`, `\p{N}`... (a General_Category, a group of them by its first letter, `LC` for cased letters, `Any`) with their negations `\P{L}` and `\p{^L}`, inside or outside a bracket class. Look-ahead `(?=...)` and `(?!...)` and look-behind `(?<=...)` and `(?<!...)` test the text at a position without taking it; a look-behind must have one width (`(?<=ab|cd)` is allowed, `(?<=a+)` and `(?<=ab|c)` are errors), and the groups inside a look-around do not capture. There are no back-references. A pattern without look-around takes time linear in the text, so no input can make a match run away; each look-around runs at most once at each position of the text, so a look-ahead that reads to the end can make the time grow with the square of the text.
- **How a search runs.** A fast automaton built on the fly finds where a match may end, then a step-by-step matcher decides what matched and where each group is. Patterns that grow past 512 automaton states, or that can match the empty text, use the step-by-step matcher alone. Both give the same match.
- **Matching.** A match is the leftmost one, and among those the one the pattern prefers: alternatives in order, greedy repetitions as long as they can be. `regex.matches(text)` asks for the whole text; `find`, `findAll`, `containsMatchIn`, `replace` (with `$1`, `${name}` and `$$` in the replacement) and `split` search. A `RegexMatch` gives its `start` and `end` as `StrIndex`, its `value`, and each group by number or name, null for a group that took no part. On `String`, `s.matches(regex)` and `s.find(regex)` (a `StrIndex`) read the same.
- **Patterns made at run time.** `Regex.parse(text)` is a `Result<Regex, RegexError>`. `Regex(text)` with text that is not a literal is checked the first time it is used, and a pattern that is not valid fails there.
- **Sharing.** A `Regex` is a `shared class` with no `var` field: its pattern is compiled once, when it is made, and each search keeps its own working state, so one `Regex` serves every fiber at once without a lock. A pattern used across a program is a `lazy let WORD = Regex(r"\w+")`, compiled at its first use; it cannot be a `const`, which holds data and no class instance.

**Status:** implemented in Dovy in the prelude, a parser, a compiler to instructions and a Pike VM, in every build and the reference interpreter (`run/regex.dovy`, `run/regex_runtime_pattern.dovy`, look-around and sharing in `run/regex_lookaround.dovy`). A literal pattern is checked by running the prelude's own parser at compile time (`errors/regex_literal.dovy`). Match positions agree with a backtracking engine on every pattern of the test set; a group inside a repetition whose body can match nothing may report the last non-empty iteration where a backtracking engine reports an empty one. Unicode classes are read from the General_Category table (`run/char_unicode.dovy`). Not yet: a literal prefix scan and a DFA for speed.

## 17.5 A web service

```kotlin dovy
import dovy.http.{Server, Request, Response, Router}
import dovy.sql.{Pool, Row}
import dovy.observe.log

@Derive(Json, Row)
value Todo(id: Int, title: String, done: Bool = false)

@Derive(Json)
value NewTodo(title: String)

shared class TodoRepo(db: Pool) {
    pub fun all(): Result<List<Todo>> =
        db.query<Todo>("select id, title, done from todos order by id")

    pub fun add(todo: NewTodo): Result<Todo> =
        db.queryOne<Todo>("insert into todos (title) values (?) returning *", todo.title)
}

fun routes(repo: TodoRepo) = Router()
    .get("/todos") { _ -> Response.json(repo.all()?) }
    .post("/todos") { req ->
        let body = req.json<NewTodo>().ok() ?? return Response.badRequest("invalid body")
        Response.json(repo.add(body)?, status = 201)
    }
    .use(log.requests())

fun main(): Result<Unit> {
    let db = Pool.connect(os.env("DATABASE_URL") ?? "postgres://localhost/todos")?
    Server(port = 8080).serve(routes(TodoRepo(db)))
}
```

- Each request runs on its own fiber. The handler is ordinary blocking code.
- A handler may return a `Response` or a `Result<Response>`; an `Err` becomes a 500 with the error logged.
- A failure in a handler or a middleware (chapter 9.6) is caught by the router: the request is answered 500 with the body `internal server error`, the failure and its trace go to the standard error, and the server goes on. A failure in a WebSocket or event-stream handler ends that connection only, and one in a streamed route ends its response; each is written to the standard error.
- A header's name and value hold no carriage return, line feed or NUL: `Headers.with`, `Headers.set` and `Response.withHeader` fail on one, and a `Header` built by hand is written with a space in its place.
- Query parameters are always bound, never interpolated. `db.query("... $id")` with an interpolated string is a compile error.
- `req.json<T>()` parses and validates in one step, using the `Json` implementation derived at compile time.

**Status (`http`).** HTTP/1.1, HTTP/2 and HTTP/3 are written in Dovy.

Server:

- `Router` matches methods and paths with `{name}` and `{name...}` segments, answers `HEAD` from `GET`, and gives 404 and 405.
- `Server(host, port, workers).bind().serve(router)` serves each connection on a worker fiber, with keep-alive, chunked bodies and a body limit. `close()` lets the requests in flight finish. A client has `requestTimeout` (60 s unless told otherwise) to send a request, with a second more for each KiB of its body, and the same time to read each part of its answer; on a route that streams its body, to send each piece of it. A request whose body could end in two places (two lengths, a length beside `Transfer-Encoding`, a length that is not plain digits, a space before a header's colon) is answered with 400. HTTP/2 allows 100 streams at once and 256 KiB of decoded headers. Of the bodies that arrive together on one connection it keeps about twice `maxBody`: the client waits to send the others. It prepares about 16 MB of large answers ahead of a client that has yet to take them. Of a route that has not answered yet it prepares 8 answers at a time, until one shows how large they are. Tested by `run/http_framing.dovy`, `run/http2_limits.dovy`, `run/http2_many_bodies.dovy`, `run/http2_large_answers.dovy`, `run/http2_first_answers.dovy` and `run/http_slow_client.dovy`.
- `Router.use(m)` adds middleware, which runs for every route, before the upgrade of a WebSocket and the first byte of an event stream or a streamed response: one that answers without calling `next` refuses it. `Router.websocket` upgrades to a WebSocket. `Router.events` streams server-sent events. `Router.stream` streams request and response bodies, over HTTP/2 and HTTP/1.1; `Exchange.abort` breaks a response off.
- `Server(tls = ...)` serves HTTPS. HTTP/2 is offered by default over TLS. `http.serveHttp3(router, tls)` serves HTTP/3 over QUIC, with bodies of `maxBody` bytes at most.

Client:

- `http.send`, `get`, `post` and `postText`, with `https` URLs and `timeout`. `Url.parse` refuses a space, a control character and a host that can be read in two ways (`http://a@b@c/`). Tested by `run/outside_input.dovy`.
- `http.Client` keeps a connection per origin, HTTP/1.1 or HTTP/2. `sendAll` sends requests together on one HTTP/2 connection. When a kept connection had been closed, only a request that may be sent twice is sent again: a `POST` gives the error.
- `http.Pool` shares HTTP/1.1 connections between fibers: `send` for whole messages, `open` for streamed ones. A request that may be sent twice is sent again when a kept connection had been closed.
- `http.tunnel` passes a WebSocket on to another server. Tested by `run/http_shared_pool.dovy` and `run/http_shared_pool_tls.dovy`. Not yet: HTTP/2 in a `Pool`, and a tunnel over TLS 1.2.
- `WebSocket.connect`, `EventSource.open` and `Client.stream`.
- Proxies, read from the environment as curl and Go read them: `HTTPS_PROXY` for `https` URLs, `HTTP_PROXY` for `http` ones (ignored in a CGI program, where a request's `Proxy:` header lands), `ALL_PROXY` for both, each also in lower case, and `NO_PROXY` (host names covering their subdomains, `.domain`, `host:port`, addresses, IPv4 ranges such as `10.0.0.0/8`, `*`). `localhost` and loopback addresses always go direct. A plain `http` request goes to the proxy with its whole URL; `https`, WebSockets and HTTP/2 with prior knowledge go through a `CONNECT` tunnel, so TLS runs end to end. `user:password@` in the proxy's URL sends basic credentials. `Client(proxy = Proxy(https = "http://proxy:3128"))`, `Proxy.none()`, and the `proxy` parameter of `WebSocket.connect` and `EventSource.open` choose otherwise; `proxy.forUrl(url)` tells which proxy a URL would use. Tested by `run/http_proxy.dovy` against a proxy written in the test. Not yet: `https://` and SOCKS proxies.

`Request` has `header`, `param`, `queryParam`, `bodyText` and `json<T>()`. `Response` has `text`, `html`, `json(value)`, `bytes`, `empty`, `notFound`, `badRequest` and `redirect`.

Not yet:

- For QUIC: congestion control beyond a fixed window, migration, 0-RTT, Retry, ECN and the anti-amplification limit.
- QPACK's dynamic table and the HPACK dynamic table when encoding.
- WebSocket compression and subprotocols, and HTTP/2 priorities.
- Handlers returning `Result`.

The same service written with declarative routes, dependency injection, configuration and checked queries is in [chapter 24](24-conveniences.md#245-http-endpoints-and-clients).

## 17.6 Time

`Instant` is a point on the timeline; `Duration` is a length of time; `Date`, `Time` and `DateTime` are calendar values without a zone; `ZonedDateTime` has one. They are distinct types, so a local time cannot be compared with an instant by accident. Arithmetic uses operators: `deadline - Instant.now() > 5s`.

| Type | Holds | Example |
|---|---|---|
| `Instant` | A point on the timeline, in nanoseconds since 1970 UTC | `Instant.now()` |
| `Duration` | An exact length of time | `90s`, `2h + 30min` |
| `Period` | A calendar length in years, months and days | `Period(months = 1)` |
| `Date`, `Time`, `DateTime` | A calendar date, a time of day, both, with no zone | `Date(2026, 12, 6)` |
| `ZonedDateTime` | A date and time in a time zone | `dt.atZone("Europe/Paris")` |
| `TimeZone` | A zone from the IANA time-zone database | `TimeZone("America/New_York")` |

- `Duration` is exact and `Period` follows the calendar: adding `Period(months = 1)` to 31 January gives 28 or 29 February, and adding `24h` across a daylight-saving change is not the same as adding `Period(days = 1)`. The types keep the two apart.
- A time-zone name written as a literal, `"Europe/Paris"`, is checked against the embedded database at compile time.
- A local time that a daylight-saving change skips or repeats is resolved explicitly: `atZone` takes `ambiguous = Earlier | Later | Fail`, with `Earlier` as the default.
- Parsing and formatting use ISO 8601 by default and patterns checked at compile time otherwise: `date.format("dd MMM yyyy", locale = fr)`.
- The current time comes from the `Clock` in context ([chapter 11](11-concurrency.md#119-context-values)), so tests replace it with `test.clock`.

**The implementation is Dovy's own**, written in Dovy, not a binding to a platform library. Only the current time and the monotonic clock come from the operating system. This gives the same results on every target, WebAssembly included, with no dependency on what the machine has installed. The IANA time-zone database is embedded in the binary by default, compressed and including only the zones a program can reach when they are known at compile time. `[time] tzdata = "system"` in `dovy.toml` uses the operating system's copy instead. The embedded copy is updated with each release of the `dovy` tool.

**Status (`time`).** `Duration` is in the prelude, and the `time` package is written in Dovy under `src/std/time/`.

- `Duration` has its operators, its parts and ISO 8601 text both ways.
- `Instant`, `Date`, `Time`, `DateTime` and `Period`, with ISO 8601 text.
- `TimeZone` from the embedded IANA database (2026f), a fixed offset or the system. Daylight saving and transitions are exact.
- `ZonedDateTime` with `atZone`, `inZone` and a choice for gaps and overlaps.
- `format(pattern, locale)` and `parse(text, pattern, locale)` with CLDR pattern letters, in English, French, German, Spanish, Italian, Portuguese and Dutch.
- Zone names and patterns written as literals are checked at compile time.

Not yet: dropping the zones a program cannot reach, `[time] tzdata = "system"`, the system zone on Windows, the rest of CLDR's locales and the `Clock` in context.

## 17.7 Logging and observability

```kotlin dovy
log.info("order placed", orderId = order.id, total = order.total)
```

Logging is structured: a message plus named fields, written as text in development and JSON in production. Fields from the surrounding context ([chapter 11](11-concurrency.md#119-context-values)) are added automatically. `trace.span("name") { ... }` records timing and propagates across tasks and HTTP calls.

**Status:** `log`, `metrics` and `trace` are written in Dovy; what they have is in the status of [24.8](24-conveniences.md#248-observability). Fields are passed as a list (`[field("orderId", order.id)]`) until named arguments can be collected, and context fields wait for context values (11.9).

## 17.8 What is written in Dovy, and what is bound

A standard library that behaves the same on every target has to be mostly Dovy's own. Each area is one of three kinds:

- **Native**: written in Dovy, the same code on every target.
- **Audited binding**: an established, audited library compiled from source into the binary through the C ABI ([chapter 15](15-interop.md)), with a Dovy API on top. Nothing is loaded from the machine at run time.
- **Host**: provided by the operating system, or by the WebAssembly host through WASI or browser APIs.

The rule: **Dovy writes its own code wherever behaviour must be identical everywhere and correctness can be tested exhaustively. It binds where an independent implementation would add risk, above all in cryptography. It uses the host only for what only the host can do**: clocks, entropy, files, sockets and the time-zone data when asked to.

| Area | Kind | What is in it | Why |
|---|---|---|---|
| Collections | Native | `List`, `Map`, `Set`, `Deque`, `PriorityQueue`, `SortedMap`, `SortedSet`, `BitSet`, `LinkedList`, `Seq`, concurrent collections | They depend on value types, copy-on-write and reference counting, which no foreign library knows about |
| Strings and Unicode | Native | UTF-8 `String`, grapheme clusters, normalization (NFC, NFD, NFKC, NFKD), case mapping and folding, segmentation, collation | Results must match across targets. The Unicode tables are generated from the Unicode data files at build time and updated with each release |
| Regular expressions | Native | Linear-time engine with no backtracking, compiled at build time from literals | Predictable time on hostile input, and checking at compile time |
| Formatting and parsing | Native | Interpolation specs, numbers, `Decimal`, dates; locale data from CLDR in `i18n` | Same output on every target |
| Numbers | Native | `BigInt`, `Decimal`, `Rational`, `Complex`, `math` functions, SIMD | Exact, portable results. Elementary functions are correctly rounded where the cost allows and documented where it does not |
| Linear algebra | Audited binding | BLAS and LAPACK for `tensor` | Decades of tuning that cannot be matched; a portable native fallback exists for WebAssembly |
| GPU libraries | Audited binding | cuBLAS, cuDNN and NCCL; rocBLAS and MIOpen; Metal Performance Shaders; oneDNN | Vendor-tuned kernels are the fastest code for their hardware; Dovy calls them directly, with no copies |
| GPU kernels, fusion, autodiff | Native | `@Kernel`, tensor fusion, `math.diff`, `ml` | Compiled by the Dovy compiler, so they are optimized together with the program |
| Date and time | Native | 17.6 | Same results everywhere; only the clocks are host |
| Random numbers | Native generators, host entropy | Seeded generators for simulations and tests; `crypto.random` reads the system's secure source | Reproducible sequences need a fixed algorithm; secrets need the operating system |
| I/O and files | Native over host | `Reader`, `Writer`, buffering, `Path`, `File`, directories, watching | Calls to the operating system or to WASI, integrated with the fiber scheduler |
| Networking | Native over host | TCP, UDP, DNS resolution, Unix sockets | Sockets are host; the event loop, timeouts and cancellation are Dovy's |
| HTTP | Native | HTTP/1.1, HTTP/2, HTTP/3 over QUIC, WebSocket, server-sent events | Protocol code is parsing and state machines that Dovy writes safely and tests with fuzzing. In the browser, `http` uses `fetch` and the browser's WebSocket |
| TLS | Audited binding for the primitives, native protocol | TLS 1.3 and 1.2, certificate validation, ALPN, hybrid post-quantum key exchange | The state machine is written in Dovy, which removes the memory-safety bugs that have dominated TLS vulnerabilities; every cryptographic operation goes to the audited library. Root certificates come from the operating system, or from an embedded bundle where there is none |
| Data formats | Native | JSON, TOML, YAML, CSV, XML, MessagePack, Protocol Buffers, Base64, hex, URL encoding | Generated per type at compile time (chapter 24); a foreign library could not use the derived code |
| Compression | Audited binding | gzip and deflate, zstd, brotli | Mature implementations, tuned and fuzzed for years. Rewriting them adds risk for no gain |
| Cryptography | Audited binding | Below | Below |
| Databases | Native API; drivers outside the core | `sql` and `data`; the `db-drivers` packages speak the PostgreSQL, MySQL and MongoDB wire protocols natively and bind SQLite | Network protocols are parsing; SQLite is an embedded engine best used as it is. Each driver follows its vendor's releases, so it is a package, not part of the standard library (17.2) |
| Kafka | Binding, outside the core | The package `kafka`: librdkafka's C API, its event queues polled by parked fibers in place of its callbacks | The clients of every other language wrap librdkafka; its protocol, batching, idempotence and transactions are years of work, and a binding gets them whole |
| Time-zone data | Embedded, or host | 17.6 | |

### Cryptography

**Dovy does not implement cryptographic primitives itself.** Writing them correctly is not enough: they must run in constant time, resist side channels and be validated, and an independent implementation is a source of exactly the bugs users can least afford. The `crypto` module is a Dovy API over one audited library compiled into every binary: **AWS-LC**. It is maintained, fuzzed and formally verified in parts, it includes ML-KEM in a FIPS 140-3 validated module, and it implements ML-DSA.

| Group | Algorithms |
|---|---|
| Hashes | SHA-256, SHA-384, SHA-512, SHA3-256, SHA3-512, BLAKE2b; SHAKE128 and SHAKE256 |
| Message authentication and key derivation | HMAC, HKDF |
| Authenticated encryption | AES-128-GCM, AES-256-GCM, ChaCha20-Poly1305 |
| Classical signatures and key exchange | Ed25519, ECDSA P-256 and P-384, RSA-PSS for verification and legacy use, X25519, ECDH P-256 |
| Post-quantum | ML-KEM-768 and ML-KEM-1024 (FIPS 203) for key encapsulation; ML-DSA-65 and ML-DSA-87 (FIPS 204) for signatures |
| Hybrid key exchange | X25519 + ML-KEM-768, used by default in TLS 1.3 |
| Passwords | Target default: Argon2id. Until available, `security.Passwords` and hosted pages use PBKDF2-HMAC-SHA-256 with 600,000 iterations for new hashes. Each verifier must continue to read its own historical formats. |
| Randomness | `crypto.random`, from the operating system's secure source |
| Certificates | X.509 parsing, and chain validation as a separate step, PEM and DER; PKCS#8, PKCS#12 and PKCS#7 key stores (17.11) |

- **Safe by construction.** The API takes and returns typed keys, nonces and tags, not byte arrays: a 256-bit AES key cannot be passed where an Ed25519 key is expected. Nonces for AEAD are generated by default. Comparing secrets is constant-time, and secret types are `@Hidden` and wiped when freed.
- **No obsolete algorithms by default.** MD5, SHA-1, DES, RC4 and unauthenticated modes are absent from `crypto`. They exist only in `crypto.legacy`, for reading old data and migrated code, and every use draws a lint. Naming them is another matter: `crypto.algorithms` identifies every algorithm, obsolete ones included, without implementing any (17.11).
- **Post-quantum by default where it matters.** TLS negotiates the hybrid X25519 + ML-KEM exchange first. `crypto.sign` and `crypto.seal` take an algorithm parameter whose default can move to post-quantum algorithms in a new edition without changing call sites.
- **On WebAssembly**, the same library is compiled into the module and draws entropy from the host, so the same algorithms are available in the browser and at the edge.
- **FIPS mode.** `[crypto] fips = true` in `dovy.toml` restricts the module to validated algorithms and the validated build of the library.

*Status (`crypto`): the package calls AWS-LC 0.47, linked statically into programs that import `crypto` or `net.tls` and into no other. It has `digest` with SHA-256, SHA-384, SHA-512, SHA3-256 and SHA3-512, `hmac`, `hkdfExtract` and `hkdfExpand`, `random`, constant-time `equal`, `AeadKey` for AES-128-GCM, AES-256-GCM and ChaCha20-Poly1305 with generated nonces by default (`seal`, `open`) and caller-chosen ones (`sealWith`), `X25519Key` and `P256Key` for agreement, `MlKemKey` and `encapsulate` for ML-KEM-768 and ML-KEM-1024, `SigningKey` for Ed25519 (generated or from a seed), ML-DSA-65 (`generateMlDsa65`, kept as PKCS #8 with `toDer` and `fromDer`), ECDSA and RSA (PKCS #8 DER) with `sign` and `publicKeyInfo`, `rsaEncrypt` and `rsaDecrypt` with RSA-OAEP over SHA-256 (or SHA-1, `RsaOaep.Sha1`, for protocols that require it), and `verify` for ECDSA, RSA-PSS, RSA PKCS #1 v1.5, Ed25519 and ML-DSA-65 against a SubjectPublicKeyInfo, which refuses a key of another algorithm. Secrets are `@Hidden`. Tested by `run/crypto.dovy` against the published vectors of FIPS 180-4, FIPS 202, RFC 4231, RFC 5869 and RFC 8439. `crypto.bcrypt` is written in Dovy: `bcrypt.verify(password, hash)` checks the `$2y$`, `$2b$` and `$2a$` hashes of PHP's `password_hash`, Python's and Ruby's bcrypt and OpenBSD (refusing `$2x$`, in constant time), and `bcrypt.hash(password, cost = 10)` makes `$2y$` hashes with a random salt (cost 10 takes about 65 ms in a release build); tested by `run/crypto_bcrypt.dovy` against hashes made by Python's bcrypt.

**Status (`net.tls`).** TLS 1.3 is written in Dovy over the `net` sockets.

- Client and server, with key updates, ALPN, server names and alerts.
- Key exchange: hybrid X25519MLKEM768 (post-quantum), X25519 and P-256.
- Suites: AES-128-GCM, AES-256-GCM and ChaCha20-Poly1305.
- `TlsStream.connect(host, port)` checks the server's chain with `x509.verify` against the system's roots or given ones, and checks its name. On Windows those are the roots of its certificate store trusted for servers, without the certificates it refuses; a root Windows has not fetched yet is asked of it when a chain needs it.
- `TlsStream.accept(tcp, TlsServerConfig(chain, key))` serves with an ECDSA, RSA-PSS or Ed25519 key.
- The client also speaks TLS 1.2 to older servers, and refuses downgrades.
- Tested against OpenSSL, PostgreSQL and public servers.

Not yet: a TLS 1.2 server, session resumption, 0-RTT, client certificates, OCSP and revocation, and name constraints.

X.509 parsing is available in `crypto.x509`. Not yet in `crypto`: SHAKE and BLAKE2b, Argon2id, scrypt, `crypto.legacy`, wiping freed secrets, FIPS mode, WebAssembly, and targets other than the machine `dovy` runs on.*

## 17.9 Stability

Every public API carries a stability level: stable, `@Experimental`, or `@Deprecated`. Stable APIs change only with a new edition. An API with no mark is stable, except in the packages listed here, whose public API may still change in a minor release:

**May still change:** `tensor`, `gpu`, `ml`, `learn`, `jupyter`, `cluster`, `fencing`, `data`, `video`, `audio`, `python`, `golang`, `javalib`, `rustbridge`, `cppbridge`, `board`, `browser`.

The API of every other package, the prelude included, is recorded declaration by declaration in `src/compiler-rs/dovy_cli/tests/stable-api.txt`, and a test compares the library with it: removing a declaration or changing its signature fails until the change is recorded on purpose. New APIs may be added at any time; one that is not settled is marked `@Experimental("feature")`, and using it is an error until the package that does lists the feature ([26.5](26-evolution.md#265-changing-the-language)).

The standard library follows the same visibility and documentation rules as user code and is written almost entirely in Dovy.

## 17.10 Files, bytes and memory for systems software

Databases, storage engines, data loaders and caches need control that ordinary services do not. It is in the standard library, in safe code.

**Durable files.** `fs.File` offers, besides streams:

| Operation | Meaning |
|---|---|
| `file.readAt(offset, into = buf)`, `file.writeAt(offset, bytes)` | Positional I/O, with no shared cursor, so many fibers use one file at once |
| `file.sync()`, `file.syncData()` | Wait until the data and metadata, or the data alone, are on stable storage (fsync, fdatasync, `F_FULLFSYNC` on macOS) |
| `file.dataSync()` | A `DataSync` value that runs `syncData` from any fiber (`run()`), so several open files are synced side by side; valid while the file is open |
| `fs.syncDir(path)` | Make a create, rename or delete in a directory durable |
| `file.allocate(offset, length)` | Reserve space ahead of writes |
| `File.open(path, direct = true)` | Direct I/O around the page cache, where the system has it; buffers and offsets must be aligned, which `Bytes.aligned` gives and the call checks |

On Linux these go through `io_uring` and park only the fiber ([11.1](11-concurrency.md#111-fibers)); elsewhere they use the I/O thread pool. In tests, the simulated file system of [19.9](19-testing.md#199-concurrency-in-tests) replaces them.

**Views of bytes.** A `value` whose fields are all fixed-size numbers, arrays of them, or other such values has a canonical little-endian layout ([29.3](29-distributed-execution.md#293-what-may-cross-machines)). For exactly those types, `bytes.view<T>(at = offset)` reads a `T` in place and `bytes.viewList<T>(at = offset, count = n)` gives a read-only list over the bytes, without copying; length and alignment are checked once, when the view is made, and `bytes.write(at = offset, value)` writes one back into a mutable buffer. No pointer and no unsafe code is involved, and a type with any other field is rejected at compile time with the field named.

**Status (bytes and memory).**

- `Bytes` and `ByteBuffer` are in the prelude: hex, base64, slices, search, and integers read and written at an offset in either byte order.
- `fs` reads and writes whole files as bytes. `File` reads and writes at the cursor or at an offset, and `readInto` reuses one buffer for a loop of reads.
- `File.open(path, direct = true)` bypasses the page cache. `file.allocate` reserves space.
- `bytes.view<T>(at)` and `viewList<T>` read values in place with C's layout. `buffer.write(at, value)` writes one.
- `Bytes.allocate(size, hugePages = true)` asks Linux for huge pages.
- The `memory` package has nested `Budget`s, `Lease`s that give their bytes back, and stats per budget, per fiber and per size class.
- `fs.walk` and `fs.modified` are in.

Not yet: arenas charged to a budget, budgets as metrics, huge pages on macOS and Windows, and slices that do not copy.

**Deleting.** `fs.remove(path)` deletes a file or a symbolic link, `fs.removeDir(path)` an empty directory, and `fs.removeAll(path)` whatever is at `path`: a file, or a directory with everything in it, however deep. `removeAll` never follows a symbolic link: a link, given or found inside, is deleted itself and what it leads to stays. Nothing at `path` is not an error, so a cleanup may run twice; when something cannot be deleted the error says so, and what was deleted before it stays deleted.

```kotlin dovy
import dovy.fs

fun rebuilt(out: String): Result<Unit, fs.IoError> {
    fs.removeAll(out)?
    fs.createDir(out, parents = true)?
    return fs.writeText(fs.join(out, "index.html"), "<p>fresh</p>")
}
```

**Links and permissions.** `fs.symlink(target, path)` makes a symbolic link at `path` that leads to `target`, kept as written (a relative target is read from the link's directory), and fails with `AlreadyExists` when something is at `path`. `fs.readLink(path)` gives the target as it was written, also of a link that leads nowhere; `fs.isLink(path)` tells a link from what it leads to, which `fs.exists`, `fs.info` and the reading functions follow. `fs.remove` removes the link and leaves its target. `fs.mode(path)` gives the permission bits as Unix writes them and `fs.setMode(path, 0o755)` sets them:

| | Unix | Windows |
|---|---|---|
| `fs.symlink` | Any user | Administrators, and every user in developer mode; otherwise `PermissionDenied` |
| `fs.mode` | The twelve permission bits | `0o666` for a file and `0o777` for a directory, `0o444` and `0o555` when read-only |
| `fs.setMode` | Sets the bits | Only the owner's write bit (`0o200`) counts: without it the file is read-only |

`fs.walk` reports links as `EntryKind.Link` and follows them only when asked.

**Status (links and permissions):** compiled on Unix and Windows and in the reference interpreter; tested by `run/fs_links_modes.dovy`.

**File locks.** Programs that share files agree on who may change them with the lock of a file they all open:

```kotlin dovy
import dovy.fs

fun rewrite(state: String): Result<Unit, fs.IoError> {
    use lock = fs.File.update("state.lock")?
    lock.lock()?                         // parks until no other program holds it
    fs.writeText("state.json", state)?
    return Ok(Unit)                      // closing the file gives the lock back
}
```

`file.lock()` takes the lock alone and `file.lock(shared = true)` with every other holder that shares it, as readers do while a writer waits. Both park the fiber until the lock is free, can be cancelled, and can be bounded with `timeout`. `file.tryLock()` takes it only if it is free now and says whether it did. `file.unlock()` gives it back, and so does closing the file; when a program ends, however it ends, the system gives back what it held, so a crash never leaves a lock behind. The lock belongs to the open file, not to the path or the program: two `File` values opened on one path exclude each other inside one program as they do between two. It is advice, on every system: it stops only those who ask for it, and reading or writing the file needs no lock. Lock a file beside the data (`state.lock`) when the data is replaced by renaming, since a lock stays with the file that was opened. Network file systems may not keep locks; the simulated disk does.

Asking again in the other way, shared after alone or alone after shared, gives up the lock held and then takes the new one: another program may take it in between, and nothing is held if the new one is not free. On Unix the lock is `flock`'s; on Windows it is `LockFileEx` on one byte far past the end of the file, so that the file can still be read and written by those who hold no lock.

**Status (file locks):** compiled on Unix and in the reference interpreter, and kept by the simulated disk; tested by `run/fs_lock.dovy`, and between programs by the build tool's own lock ([18.10](18-tooling.md#1810-build-cache)). The Windows side compiles and has not been run.

**The standard streams.** `fs.stdin()`, `fs.stdout()` and `fs.stderr()` are the program's standard input, output and error as files, the same on every system (a program does not open `/dev/stdin`, which only Unix has). They carry bytes as they are, with no translation of line endings, so a program can speak a framed protocol over them, as a language server does:

```kotlin dovy
import dovy.fs

fun main() {
    let input = fs.stdin()
    let out = fs.stdout()
    var length = 0
    while true {
        let line = (input.readLine().ok() ?? "") ?? ""
        if line == "" {
            break
        }
        if line.startsWith("Content-Length:") {
            length = line.drop(15).trim().toInt() ?? 0
        }
    }
    var body = ""
    while body.byteCount < length {
        let more = input.read(length - body.byteCount).ok() ?? ""
        if more == "" {
            break
        }
        body = body + more
    }
    out.write("Content-Length: ${body.byteCount}\r\n\r\n$body").ok()
}
```

On the standard input `read(max)` and `readBytes(max)` give what has arrived, at most `max` bytes, without waiting for more, and nothing at the end of the input; text is never cut inside a character. `readLine`, `readAll`, `lines()` and `chunks()` work as on any file. A file keeps what its `readLine` read ahead and gives it to its next `read` or `readBytes`, so a program reads its input through one file, or through the prelude's `readLine()`, not through several. What is written to `fs.stdout()` appears at once, after everything `print` wrote. Closing one of the three files, by `use`, `finish()` or the end of its owner, leaves the stream open.

**Status (standard streams):** compiled, on Unix and Windows (the runtime maps the files to the process's standard handles), and in the reference interpreter. Tested by `run/fs_stdin.dovy`; the language server of the compiler written in Dovy reads its messages through `fs.stdin()`.

**Walking a tree.** `fs.walk(root, maxDepth = null, followLinks = false, sameDevice = false)` is a lazy `Seq` over everything under `root`, parents before their contents and names in sorted order, so two runs give the same sequence. Each element is `Entry(path, kind, depth)` or `Failed(path, error)`: a directory that cannot be read, or an entry that vanished, is reported in place and the walk goes on. Symbolic links are reported and not followed; with `followLinks = true` a directory already on the current path, known by its device and file number, is reported as `Failed` with `LinkLoop` instead of being entered again. `skip = { entry -> ... }` prunes a directory before it is read. Memory is proportional to the depth, not to the size of the tree.

**Memory.** `memory.Budget(limit = 8 * 1024 * 1024 * 1024)` bounds the memory of one part of a program ([10.10](10-memory.md#1010-allocation)); `Bytes.aligned(size, alignment = 4096)` and `Bytes.allocate(size, hugePages = true)` give buffers for direct I/O and large caches; `memory.stats()` reports the allocator's use per size class, per budget and per fiber. A refused reservation is kept as the budget's `pressure`, which the caches charged to it give back as they work, then `relieve` ([28.3](28-collections-and-streams.md#283-the-collections)).

## 17.11 Reading what is not trusted

Scanners, monitoring agents, proxies and certificate managers read certificates, keys, sessions and records that they must not trust. Reading and trusting are separate operations, with separate types, so one cannot be mistaken for the other.

```kotlin dovy
import dovy.crypto.x509.{Certificate}
import dovy.crypto.algorithms.{AlgorithmId, Status}

fun isWeak(der: Bytes): Result<Bool> {
    let cert = Certificate.parse(der)?               // parses; proves nothing
    let old = cert.signatureAlgorithm.status != Status.Current
    let small = match cert.publicKey.key {
        Rsa(modulus, _) -> modulus.bitLength < 2048
        else -> false
    }
    Ok(old or small or not cert.publicKey.algorithm.quantumSafe)
}
```

**Certificates and keys, parsed without validation.** `Certificate.parse` takes DER or PEM and checks only that the structure is well formed. An expired, self-signed, MD5-signed certificate with a 512-bit key and extensions nobody knows parses like any other.

| Member | Gives |
|---|---|
| `version`, `serial` | The serial as a `BigInt` |
| `signatureAlgorithm` | An `AlgorithmId`, with its parameters |
| `issuer`, `subject` | Names, attribute by attribute, in order, with the raw bytes |
| `notBefore`, `notAfter` | Instants |
| `publicKey` | A `PublicKeyInfo`: its `algorithm`, and `key`, one of `Rsa(modulus, exponent)` with `BigInt` fields, `Ec(curve, point)`, `Ed25519(bytes)`, `MlDsa(parameters, bytes)`, `MlKem(parameters, bytes)` or `Other(oid, bytes)` |
| `extensions` | Every extension with its OID, criticality and bytes; typed readers for the common ones (`subjectAltNames`, `keyUsage`, `basicConstraints`, `authorityKeyId`, and the rest of RFC 5280), `null` when absent |
| `raw`, `tbsBytes`, `signature` | The exact bytes, for fingerprints and for checking the signature elsewhere |

- A `Certificate` is a description. It is not accepted where trust is needed: TLS and signature checks take a `VerifiedChain`, which only `x509.verify(chain, roots, at = now)` produces, or a key the program built itself. `PublicKeyInfo.toVerifyKey()` exists for the algorithms `crypto` implements, and nothing converts a description into trust without that call being written.
- Requests (`CertificateRequest`), revocation lists and OCSP responses parse the same way.
- Limits on size and nesting are fixed, so hostile input costs bounded time and memory, and an error gives the byte offset.

**Algorithm identifiers, apart from implementations.** `crypto.algorithms` is a registry of data. It names every algorithm a tool may meet, including those `crypto` will never implement.

| Member of `AlgorithmId` | Gives |
|---|---|
| `name`, `oid` | `"md5WithRSAEncryption"`, `1.2.840.113549.1.1.4` |
| `kind` | `Hash`, `Signature`, `KeyExchange`, `Kem`, `Cipher`, `Mac` or `Kdf` |
| `status` | `Current`, `Legacy`, `Broken` or `Unknown` |
| `quantumSafe`, `securityBits` | Whether a quantum computer breaks it, and its classical strength |

- Lookups: `AlgorithmId.ofOid(text)`, `AlgorithmId.ofName(text)`, `tls.CipherSuite.of(code)`, `tls.Group.of(code)`, `tls.SignatureScheme.of(code)`, and the SSH names. An identifier the registry does not know is returned as `Unknown` with its number kept, never as an error.
- Naming an algorithm is not using it: `crypto.algorithms` needs no `crypto.legacy` and draws no lint. Reporting that a peer offers RC4 is not running RC4.
- The registry is generated from the IANA and OID registries when the library is built, and a new edition is not needed to add entries.

**ASN.1 DER.** `encoding.der` is the reader and writer the certificate parser uses, public so that PKCS#8, requests, OCSP, CMS and SNMP need no second one.

- `DerReader(bytes)` reads one value at a time: `integer()` (a `BigInt`), `oid()`, `octetString()`, `bitString()`, `utf8String()` and the other string types, `time()`, `boolean()`, `nullValue()`, and `sequence()`, `set()` and `explicit(n)`, each giving a reader over what is nested, whose `finish()` checks nothing is left. `peekTag()` and `raw()` serve unknown content.
- It is strict: a length that is not minimal, or any other encoding DER forbids, is an error with its offset. `DerReader(bytes, lenient = true)` accepts the BER found in old files.
- `DerWriter` writes the same types and always produces DER.

**Key stores.** `crypto.keystore` reads and writes PKCS#8 (plain and encrypted), PKCS#12, PKCS#7 certificate bundles and PEM bundles.

- `KeyStore.inspect(bytes)` needs no password. It lists what the file says in the clear: the entries, their types and names, the encryption and integrity algorithms as `AlgorithmId`s, and the iteration counts.
- `KeyStore.open(bytes, password)` gives certificates as `Certificate` and private keys as typed keys of `crypto`, or as `PrivateKeyInfo` when the algorithm is not one `crypto` implements.
- Old stores are protected with obsolete algorithms. Opening one runs them, so that call is in `crypto.legacy` and draws its lint; inspecting it does not.
- The Java formats (JKS, JCEKS, BKS) are a first-party package outside the core, `keystore-java`, with the same interface.

**TLS sessions.** Every TLS connection has a `session`:

| Member of `TlsSession` | Gives |
|---|---|
| `version`, `cipherSuite`, `group`, `signatureScheme` | What was negotiated, as registry values; `group.quantumSafe` says whether the exchange was hybrid post-quantum |
| `peerCertificates` | The chain as the peer sent it, as `Certificate`s |
| `alpn`, `serverName`, `resumed`, `encryptedClientHello` | The rest of the handshake's outcome |
| `ocspStaple`, `certificateTimestamps` | What the peer attached |

- `tls.observe(host, port)` connects with validation off and returns an `ObservedTlsStream`. It is a different type from `TlsStream`, with a `session` and a `close` and no way to send application data, so an unvalidated connection cannot reach an HTTP client or any code written for trusted streams. The check a scanner wants is `x509.verify` on `session.peerCertificates`, whose failure says why.
- `tls.observe(..., offer = TlsOffer(versions, suites, groups))` restricts what the client offers, among what the library implements. A handshake with versions or suites it does not implement is the tool's own code, over `TcpStream`.

**DNS records.** `net.resolve` gives addresses. `net.dns` gives records:

```kotlin dovy
import dovy.net.dns.{Resolver, RecordType}

fun caa(domain: String): Result<List<String>> {
    let answer = Resolver.system().query(domain, RecordType.Caa)?
    Ok(answer.records.map { it.text })
}
```

- Typed records for `A`, `AAAA`, `CNAME`, `NS`, `SOA`, `PTR`, `MX`, `TXT`, `SRV`, `CAA`, `TLSA`, `HTTPS`, `SVCB`, `DNSKEY`, `DS` and `RRSIG`; any other type comes back as `Raw(type, bytes)`. An `HTTPS` record gives its parameters by name, the Encrypted Client Hello configuration included.
- `Resolver(servers, transport = Udp)` also speaks TCP, DNS over TLS and DNS over HTTPS. An `Answer` carries the records, their time to live, and `authenticated`: true only when the resolver validated DNSSEC itself (`dnssec = true`), never on the word of an upstream server over a plain transport.

**Status (17.11).** What exists is what TLS and DNS needed.

- `encoding.der` reads and writes DER, with byte offsets in its errors.
- `crypto.x509` reads certificates (DER or PEM) with every extension. `x509.verify(chain, roots, at, host)` is the only way to a `VerifiedChain`.
- `crypto.algorithms` names hashes, signatures, curves, ciphers and TLS suites with their status and strength.
- `crypto.keystore` opens PKCS#12, PKCS#8, PKCS#7 and PEM bundles. The package `keystore-java` opens JKS, JCEKS and BKS.
- `TlsSession` and `tls.observe` report what a connection negotiated.
- `net.dns` queries typed records over UDP, TCP, TLS or HTTPS. `queryValidated` validates DNSSEC itself from the root down.

Not yet: certificate requests, revocation lists and OCSP, writing key stores, TLS resumption and Encrypted Client Hello. The rest is scheduled in Phase 3, step 4.

## 17.12 Running programs

`os.run` starts another program, writes its standard input, collects its standard output and error, and waits for it to end:

```kotlin dovy
import dovy.os
import dovy.fs.{IoError}

fun compiles(source: String): Result<Bool, IoError> {
    let r = os.run("clang", ["-fsyntax-only", source], timeout = 60s)?
    if not r.success {
        print("clang failed (status ${r.status}):\n${r.stderr}")
    }
    return Ok(r.success)
}
```

| Parameter | Meaning |
|---|---|
| `program`, `args` | The program, found on `PATH` when its name holds no path separator, and its arguments. No shell runs in between: each argument arrives as it is, spaces and quotes included, and nothing is expanded. On Windows such a name is looked for beside the running program, in the system's directory and on `PATH`, never in the current directory; a batch file (`.bat`, `.cmd`), which Windows runs with `cmd.exe`, gets each argument quoted so that nothing in it is a command |
| `dir` | The working directory; the caller's when empty |
| `env`, `clearEnv` | Changes to the environment the program starts with, which is the caller's, or empty with `clearEnv`: a value sets a variable, `null` removes it. On Windows names compare without case |
| `stdin` | Written to the program's standard input, which then ends; the program reads end of input at once when it is empty |
| `timeout` | Past it the program is killed (`SIGKILL` on Unix, `TerminateProcess` on Windows). Output written until then is kept, and read for at most two more seconds when a program it started still holds the pipes |
| `inherit` | The program writes to the caller's standard output and error instead of having them collected |
| `group` | The program starts a group of its own, and the deadline ends every program in it: those the program started as well. See below |
| `out`, `err` | Where the standard output and the standard error go, each by itself and over `inherit`: `Redirect.Collect` (the default), `Redirect.Inherit`, the caller's own stream, or `Redirect.File(path)`, a file made or emptied when the program starts. What is not collected is empty in the result |

- The result is an `Output`: `status`, `stdout`, `stderr`, `timedOut`, `success` (status 0 and not timed out) and `signal`, the signal that ended the program on Unix, whose `status` is then minus that signal. Output is text: bytes that are not UTF-8 are each replaced by U+FFFD.
- The error is an `IoError` naming the program: `NotFound` when the program or the directory does not exist, `PermissionDenied` when it may not run, `InvalidData` for a NUL character in an argument, the directory or a variable, or a variable without a name, and on Windows for a line break in an argument of a batch file.
- A stream sent to a file is written by the program itself, as it runs: another fiber can read the file while the caller waits, which is how a program follows the output of one it started. The file is opened for writing only, with the permissions of a new file, and on Windows others may read and replace it meanwhile. A file that cannot be made is an `IoError` and nothing starts; an empty path is `InvalidData`.

```kotlin dovy
import dovy.os
import dovy.fs
import dovy.fs.{IoError}

// Builds, with the errors on the terminal as they come and the rest in a log.
fun build(log: String): Result<Bool, IoError> {
    let r = os.run("make", ["-j8"], out = os.Redirect.File(log), err = os.Redirect.Inherit)?
    return Ok(r.success)
}
```

- Input and output move together, so a program that writes more than a pipe holds while its input is still being written does not deadlock. The call parks its fiber and the wait runs on the runtime's I/O threads.
- The program gets no descriptor or handle of the caller's besides its three standard streams: on Linux and FreeBSD the pipes are made close-on-exec atomically, Apple systems start it with `POSIX_SPAWN_CLOEXEC_DEFAULT`, and Windows makes the handles inheritable only while one program at a time is started. It starts with no signal blocked and `SIGPIPE` at its default.
- On Unix it is started with `posix_spawnp`; on Windows with `CreateProcessW`, its command line quoted as the C runtime reads it back.

### Programs that keep running

`os.start` starts a program and gives back at once, with a `Process` to drive it: write to its input, read its outputs as they come, wait for it, end it.

```kotlin dovy
import dovy.os
import dovy.os.{Stdio}
import dovy.fs.{IoError}

// Sorts lines with the system's `sort`, reading its errors meanwhile.
fun sorted(lines: List<String>): Result<List<String>, IoError> {
    let sort = os.start("sort", stderr = Stdio.Pipe)?
    let complaints = async { sort.stderr.readAll() }
    let feeding = async {
        for line in lines {
            let _ = sort.stdin.writeLine(line)
        }
        sort.stdin.close()
    }
    let out = sort.stdout.lines().toList()
    await feeding
    let status = sort.wait()
    let said = await complaints
    sort.close()
    if status? != 0 {
        print("sort failed: ${said?}")
    }
    return out
}
```

`os.start(program, args, dir, env, clearEnv, stdin, stdout, stderr, group)` takes the program, arguments, directory and environment as `os.run` does, and fails with the same errors. Each of the three streams is a `Stdio`:

| `Stdio` | The program's stream is |
|---|---|
| `Pipe` | A pipe to the caller, written or read through the `Process` (the default for `stdin` and `stdout`) |
| `Inherit` | The caller's own stream (the default for `stderr`) |
| `Null` | Nothing: an input at its end, an output that is dropped |
| `File(path)` | A file: read as the input, made or emptied as an output |

A `Process` is a value holding the program's `id` (its process number) and a handle the runtime checks: it is copied freely and **every fiber may use it**, which is the point. One fiber reads the output while another writes the input and a third waits or ends the program.

| Member | What it does |
|---|---|
| `stdin.write(text)`, `writeLine(text)`, `writeBytes(bytes)` | Write all of it to the program's input, waiting while the program does not read. `BrokenPipe` once the program has closed its input or ended |
| `stdin.close()` | End the program's input: many programs work only once they have read it all |
| `stdout.read(max)`, `stderr.read(max)` | What the program has written, up to about `max` bytes of text, waiting until there is some; `""` once the program has closed the stream, at the latest when it ends. Bytes that are not UTF-8 are each replaced by U+FFFD and no character is cut |
| `readBytes(max)` | The same as `Bytes`, unchanged |
| `readAll()` | Everything until the stream ends |
| `lines()` | A `Seq<String, IoError>` of lines without their endings (`\n` or `\r\n`), ending with the stream |
| `stdout.close()`, `stderr.close()` | Stop reading: a program that writes on gets an error, or `SIGPIPE` |
| `wait()` | Wait for the program to end and give its status: what it exited with, or on Unix minus the signal that ended it. Asked again, it answers the same |
| `waitFor(timeout)` | The same for no longer than `timeout`: `null` if the program still runs |
| `status()` | The status if the program has ended, `null` while it runs, without waiting |
| `kill()` | End it at once (`SIGKILL`, `TerminateProcess`). No error for a program that has ended |
| `signal(number)` | Send a signal by its number on Unix (15, `SIGTERM`, asks a program to end); `Unsupported` on Windows |
| `close()` | Give the program up: it is killed if it still runs, its pipes are closed, and the system's record of it is released |
| `detach()` | Give it up and let it run on: the pipes are closed and it is no longer waited for |

- **Every started program is given up once**, with `close()` or `detach()`. Until then the runtime keeps its pipes and its exit status, and on Unix the system keeps a record of a program that has ended. After it every use of the `Process`, from any fiber or copy, is an `IoError` of kind `Closed`, and never touches another program that got the same process number: the handle counts the programs started. Closing again does nothing.
- A stream that is not a pipe answers `Closed`.
- **Read what you asked for.** A pipe holds some tens of kilobytes. A program that writes more to an output nobody reads waits, and never ends: read each piped output in a fiber of its own while another waits or writes, as above, or send the output to `Stdio.Null`, `Stdio.Inherit` or a file. `os.run` does this by itself and is the simpler call when the program only has to run to its end.
- `kill()` and `close()` end the program that was started, not the programs it started itself: those keep running and keep the pipes open, so a read of the output ends only when they do. **`group = true` ends them together.** The program then starts a group of its own, which holds every program it starts and those they start: a process group on Unix, a job on Windows. `kill()`, `signal(n)` and `close()` reach the whole group, also after the first program has ended, and so does the deadline of `os.run(..., timeout = t, group = true)`, which then gives back at once instead of reading for two more seconds. `detach()` lets the whole group run on.
- A group is not the default because a terminal sends Ctrl-C and its other signals to the programs of the caller's group only: a build tool that should stop with its caller stays in it. On Windows too a program shares the console of the one that started it, where there is one, and Ctrl-C reaches both; a group has a console of its own, which is not shown. A program that makes a group or a session of its own (a daemon) leaves the group on Unix; on Windows a job holds it.
- A wait or a read parks the calling fiber and holds one of the runtime's I/O threads (at most 1,024) for as long as it takes.
- A wait, a read or a write is not interrupted when its fiber is cancelled or its `timeout` block ends ([11.4](11-concurrency.md)): the cancellation shows when the call returns. Use `waitFor`, or end the program from another fiber, which makes every call on it return.

### Ending in order

A program that serves others should not be cut off in the middle of a request: when the system wants it to end, it stops taking work, finishes what it has, and leaves. The system asks before it forces: a terminal sends `SIGINT` on Ctrl-C, and `kill`, containers and service managers send `SIGTERM` and wait some seconds before `SIGKILL`. `os` lets a program hear the request.

```dovy no-run
import dovy.http.{HttpError, Router, Server}
import dovy.os

fun main(): Result<Unit, HttpError> {
    let listening = Server(port = 8080).bind()?
    let stop = async {
        os.awaitShutdown()              // parks until Ctrl-C or SIGTERM
        listening.close()               // no new connection; requests being answered finish
    }
    listening.serve(routes())?          // returns once they are done
    return Ok(Unit)
}
```

| | |
|---|---|
| `os.awaitShutdown(): Shutdown` | Parks the fiber until the program is asked to end, and says by what; other fibers run meanwhile |
| `os.shutdownAsked(): Shutdown?` | The same without waiting: `null` while nothing asked. For a loop that works between checks |
| `Shutdown.Interrupt` | The user asked: Ctrl-C in the program's terminal (`SIGINT`); Ctrl-C and Ctrl-Break on Windows |
| `Shutdown.Terminate` | The system asked: `SIGTERM`; on Windows the console closing, logoff and shutdown |

- **A program listens from its first call** of either function, and not before: a program that never calls them ends on the first request, as every program does. Once it listens, the first request no longer ends it: ending is the program's to do, by returning from `main`.
- **A second request ends the program at once**, as if it had never listened, with the status a program killed by that signal has (130 after two Ctrl-C in a shell, 143 after two `SIGTERM`). A program that hangs while it ends can always be stopped, and nothing needs `SIGKILL` to get there.
- The answer is the first request, from then on and to every fiber: several fibers may wait, and each is told.
- `awaitShutdown` waits in real time whatever clock a test has set ([19.7](19-testing.md)), and is a cancellation point ([11.4](11-concurrency.md)): a task that waits for the request is cancelled like any other when the server fails first.
- `SIGKILL` and a power cut cannot be heard. What must survive them is written durably before it is acknowledged ([17.10](#1710-files-bytes-and-memory-for-systems-software)).
- On Windows the system gives a program about five seconds after its console closes and twenty at shutdown, then ends it; on Unix the patience is the sender's (ten seconds for `docker stop`, thirty for Kubernetes by default). A program that needs longer says so to what runs it.
- `http.Server.serveUntilShutdown(app)` is the example above in one call: it serves until the program is asked to end, stops in order, and returns what asked ([24.5](24-conveniences.md)).
- The reference interpreter is never asked: `shutdownAsked()` is `null` there, and `awaitShutdown()` is refused as not supported rather than wait for ever.

*Status: implemented in the runtime for Unix (handlers for `SIGINT` and `SIGTERM` on the thread's signal stack, system calls restarted) and Windows (a console control handler), in both compilers. A fiber in `awaitShutdown` is parked and the request wakes it (on Unix the handler writes to a pipe that a thread of the runtime reads; on Windows the handler's own thread wakes it), so a program that waits does not run at all meanwhile. Tested by `run/os_shutdown.dovy` (nothing asked) in every build and the interpreter, and by the `selfhost_unit` test `programs_end_in_order_when_asked`, which builds a program and an HTTP server with both compilers and sends them `SIGTERM` and `SIGINT`: each ends in order with status 0, a request being answered is answered, a second request ends a program that hangs with the signal's status, a program that does not listen ends at the first, one request wakes every fiber that waits, a time limit and a cancellation end the wait, and on Linux the threads of a waiting program are seen not to run. Not yet: a Windows service's stop request.*

### Signals as events

A service that keeps running is told things without being stopped: by convention `SIGHUP` means "read the configuration again", and `SIGUSR1` and `SIGUSR2` are left to each program (reopen the log files after a rotation, print the state). `os.signals` gives the arrivals of one of them.

```dovy no-run
import dovy.os
import dovy.os.{Signal}

fun main(): Result<Unit, ConfigError> {
    var settings = readSettings()?
    let reloads = os.signals(Signal.Hangup)     // from here SIGHUP no longer ends the program
    let reloading = async {
        while true {
            reloads.next()                      // parks until `kill -HUP` or `systemctl reload`
            applySettings(readSettings())
        }
    }
    os.awaitShutdown()
    reloading.cancel()
    return Ok(Unit)
}
```

| | |
|---|---|
| `os.signals(signal: Signal): SignalEvents` | Makes the program listen for the signal, and gives its arrivals from now on |
| `SignalEvents.next()` | Parks the fiber until the signal has arrived since the last arrival this object told of; other fibers run meanwhile |
| `SignalEvents.arrived(): Bool` | The same without waiting: whether it arrived since the last arrival told |
| `Signal.Hangup`, `Signal.User1`, `Signal.User2` | `SIGHUP`, `SIGUSR1`, `SIGUSR2` |

- **A program listens for a signal from its first `os.signals` of it**, for as long as it runs, and not before: until then the signal ends the program, as the system has it.
- **No arrival is lost, and arrivals are not counted.** One that comes while the program is busy with the last is told by the next `next()`, at once. Several that come in between are told as one, which is how the system itself delivers signals: a signal says "look again", not how many times.
- Each `SignalEvents` follows for itself from the call that made it: two objects for one signal are each told of every arrival. A `SignalEvents` is a value that every fiber may use; where several fibers ask one of them, each arrival is told to one fiber.
- `next()` waits in real time whatever clock a test has set, and is a cancellation point, like `awaitShutdown`.
- Only these three are events. The requests to end are `Shutdown`'s, above; `SIGKILL` and `SIGSTOP` cannot be taken; the others report a failure of the program itself (`SIGSEGV`) or belong to the runtime.
- **Windows has none of these signals**: `os.signals` works there and no arrival ever comes. A program that must be told on every system listens on a socket or watches a file as well.
- The reference interpreter is reached by no signal: `arrived()` is `false` there, and `next()` is refused as not supported rather than wait for ever.

*Status: implemented in the runtime for Unix, with the handler, the pipe and the thread of "Ending in order", in both compilers. Tested by `run/os_signals.dovy` (nothing arrives) in every build and the interpreter, and by the `selfhost_unit` test `programs_end_in_order_when_asked`, which sends `SIGHUP` and `SIGUSR1` to a program built by each compiler: each arrival is told to the fiber that waits for that signal, one that comes while the program is busy is told next, a second object has its own arrivals, a time limit ends a wait, and the program ends in order when asked.*

`os.target()` names the target the program was built for as LLVM and Rust spell it (`x86_64-unknown-linux-gnu`, `aarch64-apple-darwin`, `x86_64-pc-windows-msvc`), when it runs; `Target.os()` and `Target.arch()` give the system and architecture at compile time. A program run by the reference interpreter is on the interpreter's machine. `os.cpuCount()` is the number of processors the system has online, at least 1: how many tasks of computation can run at once (the Dovy compiler sizes its parallel builds with it). Tested by `run/os_target.dovy`.

**Status (17.12).** Running programs works on Linux, macOS, FreeBSD and Windows, and in the reference interpreter.

- `os.run` gives the status and both outputs, with arguments, environment, working directory, a deadline and redirections.
- `os.start` gives a running program: several fibers can read its outputs, write its input, wait with a limit or kill it.
- `group = true` ends a program together with what it started.

Not yet: `os.run` giving bytes instead of text, resource limits, pipes on the poller instead of a thread each, and a pseudo-terminal.

## 17.13 Archives

`archive` reads and writes tar archives itself: no `tar` program is needed, so the same code works on every target. With `compress.gunzip` it covers `.tar.gz`.

`compress.gzipAt`, `deflateAt` and `zlibAt` take a `level`, from 0 to 9. Every other program reads what they write:

```kotlin dovy
import dovy.compress

fun main(): Result<Unit> {
    let page = "<li>tea</li>\n".repeat(1000).bytes()
    let quick = compress.gzipAt(page, level = 1)
    let small = compress.gzipAt(page, level = 9)
    print("${page.count} bytes, ${quick.count}, ${small.count}")
    print(compress.gunzip(small)? == page)
    return Ok(())
}
```

| `level` | For |
|---|---|
| 0 | Nothing is packed: only the format and its checksum |
| 1 | The fastest |
| 6 | What `gzip`, `deflate` and `zlib` use |
| 9 | Usually the fewest bytes, and the most time |

A few bytes may unpack to thousands of times as many. `compress.gunzip`, `inflate`, `unzlib`, `unzstd`, `brotli.decode`, `zip.unzip` and `zip.unpackZip` take a `limit`, the most bytes they may give: `compress.gunzip(body, limit = 10_000_000)?` is an error past it, before the memory is taken. Give it for data that comes from outside. `zip`, `parquet` and the PNG reader pass the size the file states.

```kotlin dovy
import dovy.archive
import dovy.archive.{TarEntry, TarKind}
import dovy.compress
import dovy.fs

fun unpack(file: String, dest: String): Result<Int, Error> {
    let bytes = compress.gunzip(fs.readBytes(file)?)?
    Ok(archive.unpackTar(bytes, dest, strip = 1)?)
}

fun pack(): Bytes = archive.writeTar([
    TarEntry("app/", TarKind.Directory, mode = 0o755),
    TarEntry("app/run.sh", data = "#!/bin/sh\n".bytes(), mode = 0o755),
    TarEntry("app/current", TarKind.Link, linkTarget = "run.sh"),
])
```

| Function | What it does |
|---|---|
| `archive.readTar(bytes)` | The entries of an archive, in order: `Result<List<TarEntry>, ArchiveError>` |
| `archive.writeTar(entries)` | The archive holding these entries, as `Bytes` |
| `archive.unpackTar(bytes, dest, strip = 0)` | Writes the entries under the directory `dest`, which it creates, and gives the number written. `strip` drops that many leading components of every path, and the entries with no more than that |
| `archive.unpack(entries, dest, strip = 0)` | The same for entries already read, for a caller that leaves some out first |

A `TarEntry` has a `path`, a `kind` (`File`, `Directory`, `Link` for a symbolic link, `HardLink`, `Other` for devices and pipes), its `data`, its permission bits in `mode`, the `linkTarget` of a link, and `modified` in seconds since 1970.

**What is read.** The ustar format with its name prefix, the long names and long link targets of GNU tar, and the `path`, `linkpath`, `size` and `mtime` records of pax headers, numbers in octal or in GNU's binary form. The checksum of every header is checked. An archive that stops inside a header or inside an entry is an error, never a shorter list. An empty input is an archive with no entry.

**What is written.** ustar, with a pax header before an entry whose path or link target does not fit, so every tar program reads the result. Owners are written as 0, and the bytes written depend only on the entries.

**Unpacking does not trust the archive.** `unpackTar` writes nothing outside `dest`:

- an absolute path, or one with a `..` component, is an error
- a symbolic link whose target leads out of `dest`, or is absolute, is an error
- an entry whose path passes through a link the archive made is an error
- a hard link is written as a copy of an entry already unpacked from the same archive, and is an error when there is none
- devices and pipes are skipped
- the set-user and set-group bits are dropped, and the owner always keeps the right to read and write what was unpacked

`linksOutside = true`, on both functions, lifts the second rule alone, for an archive trusted to name files of the machine (a toolchain made of links to the installed one): its links are made as written, and still nothing is written through them.

The entries before the refused one stay on disk: unpack into a directory of its own and remove it on an error. Where the system refuses symbolic links (Windows without the right to create them), a link to a file of the archive becomes a copy of it and any other link is skipped.

The whole archive is in memory, twice with its unpacked files while they are written: `archive` is for packages, toolchains and bundles, not for backups of many gigabytes.

*Status (17.13): implemented in Dovy (`src/std/archive/tar.dovy`) over `fs`. Tested by `run/archive_tar.dovy` in every build and the interpreter (round trip with long names, unpacking with `strip`, hard links, each refusal, archives that are cut or are not tar), and against archives made by GNU tar and bsdtar in the three formats by the tests of the Dovy-written compiler, which unpacks its downloads with it. Not yet: entries read one at a time from a file without holding the archive in memory, sparse files, extended attributes and owners restored, zip archives.*


### Zip archives

`compress.zip` reads zip archives from memory or from a file and writes them in memory. A reader over a file reads the central directory when it opens and each entry when it is asked for, so an archive larger than memory is read one entry at a time.

```kotlin dovy preview
import dovy.compress.zip.{ZipReader, unzip, unpackZip, writeZip}
import dovy.fs

fun load(): Result<Unit> {
    let zip = ZipReader.open("dataset.zip")?
    for e in zip.entries {
        if e.name.endsWith(".csv") {
            let rows = zip.read(e)?          // decompressed, size and CRC-32 checked
            print("${e.name}: ${rows.count} bytes")
        }
    }
    let small = unzip(fs.readBytes("labels.zip")?)?  // Map<String, Bytes>
    unpackZip(fs.readBytes("model.zip")?, "model")?
    fs.writeBytes("out.zip", writeZip([("notes/", Bytes.empty()), ("notes/a.txt", "hello".bytes())]))?
    return Ok(Unit)
}
```

| Function | What it does |
|---|---|
| `ZipReader.of(bytes)`, `ZipReader.open(path)` | The archive's `entries`, read from its central directory |
| `reader.read(entry)`, `reader.readFile(name)`, `reader.find(name)` | An entry's contents, decompressed and checked against its size and CRC-32 |
| `unzip(bytes)` | Every file of a small archive, by name |
| `unpackZip(bytes, dest, strip = 0)` | The entries written under `dest` with the rules of `archive.unpack`: nothing outside `dest`, no link leading out, permission bits kept |
| `writeZip(files, modified)` | An archive of names and contents; each file deflated, or stored when that is not smaller |

A `ZipEntry` has its `name`, `size`, `compressedSize`, `method`, `crc32`, `modified` (seconds since 1970), Unix `mode`, and `isDirectory`, `isLink` and `encrypted`.

**What is read.** Stored, DEFLATE and Zstandard (method 93) entries; Zip64 archives (sizes and offsets past 4 GiB, more than 65,535 entries); data descriptors; UTF-8 names, and CP437 names read as Latin-1; Unix permission bits and symbolic links. Encrypted entries and other methods (bzip2, LZMA, XZ) are refused with a `CompressError` naming them.

*Status: implemented in Dovy (`src/std/compress/zip/zip.dovy`). Tested by `run/zip_archives.dovy` (archives from Python's zipfile, Info-ZIP and a hand-made Zip64 one; a refused bzip2 entry; a damaged entry; written archives read back from a file and unpacked, links included) in every build and the interpreter. Not yet: Zip64 and Zstandard when writing, writing to a file entry by entry.*

## 17.14 Images, sound and video

Three packages read what models are trained on, written in Dovy with no system library: `image` and `audio` decode and encode the files themselves, and `video` drives the `ffmpeg` and `ffprobe` programs.

```kotlin dovy preview
import dovy.media.image
import dovy.media.image.{resize, Filter}
import dovy.media.audio
import dovy.media.audio.{resample, melSpectrogram}
import dovy.media.video.{Ffmpeg}

fun prepare(): Result<Unit> {
    let photo = image.read("cat.jpg")?.converted(3)
    let small = resize(photo, 224, 224, Filter.Area)
    let pixels = small.toTensor(channelsFirst = true)   // [3, 224, 224], 0 to 1
    image.writePng("small.png", small)?

    let sound = resample(audio.read("speech.flac")?.mono(), 16000)
    let mel = melSpectrogram(sound.samples, 16000)     // [128, frames]
    audio.writeWav("speech.wav", sound, bits = 16)?

    let ff = Ffmpeg()
    print(ff.info("clip.mp4")?)                         // VideoInfo(width=..., fps=..., ...)
    let frames = ff.frames("clip.mp4", every = 10, size = (224, 224))?
    ff.write("small.mp4", frames, fps = 2.5)?
    return Ok(Unit)
}
```

**`image`.** An `Image` is a value: `width`, `height`, `channels` (1 gray, 2 gray and alpha, 3 RGB, 4 RGBA) and its bytes row by row, channels interleaved. `image.decode(bytes)` and `image.read(path)` tell PNG from JPEG by their first bytes.

- PNG: every color type and bit depth (1 to 16, palettes, `tRNS` transparency as an alpha channel, 16-bit samples kept as their high byte), interlaced (Adam7) or not, read; `encodePng` writes 8-bit gray, gray and alpha, RGB or RGBA, choosing each row's filter.
- JPEG: baseline and extended Huffman files, gray, YCbCr at every sampling (4:4:4, 4:2:2, 4:2:0) and Adobe RGB, with restart markers; chroma is upsampled as libjpeg does, and pixels come within two steps of libjpeg's. Progressive, arithmetic-coded, lossless and CMYK files are refused with an `ImageError` naming what they are.
- `at`, `put`, `converted(channels)` (gray by BT.601 weights), `cropped`, `flippedHorizontally`, `Image.blank`; `toTensor(channelsFirst)` gives `f32` from 0 to 1 and `Image.fromTensor` takes them back.
- `resize(image, width, height, filter)`: `Nearest`, `Bilinear` (the default; centers aligned as OpenCV and PIL do) or `Area` (the mean of the pixels covered, for shrinking).

**`audio`.** An `Audio` is a value: `rate`, `channels` and its `samples` as `f32` from -1 to 1, channels interleaved; `frames`, `seconds`, `channel(c)`, `mono()`, `toTensor()` (`[channels, frames]`), `Audio.fromTensor` and `Audio.ofChannels`.

- WAV: 8, 16, 24 and 32-bit integers and 32 and 64-bit floats read (also in the extensible header); `writeWav(path, audio, bits, float)` writes 16, 24 or 32-bit integers or 32-bit floats.
- FLAC: every stream read (constant, verbatim, fixed and LPC subframes, every stereo decorrelation, wasted bits, escaped partitions); `writeFlac(path, audio, bits)` writes 16 or 24-bit files with fixed predictors, which every decoder reads back exactly. `audio.decode(bytes, limit)` refuses a file of more samples than `limit`, for files from outside: silence takes a few bytes however long it lasts. `parquet.read` and `parquet.decode` take a `limit` in bytes for the same reason.
- `resample(audio, rate)` and `resampled(signal, from, to)`: band-limited sinc interpolation with a Hann window (torchaudio's default kernel, `width` zero crossings, `rolloff`).
- `stft(signal, nFft, hop, window)` gives a `Spectrum` (`real` and `imag` as `[bins, frames]` tensors, `magnitude(power)`), centered with reflected padding as torch and librosa do; `istft` inverts it. `hannWindow`, `melFilters(bins, rate, mels, low, high)` (HTK mel scale, `[bins, mels]`) and `melSpectrogram(signal, rate, nFft = 400, hop, mels = 128, power = 2)`.

**`video`.** `Ffmpeg(program = "ffmpeg", probe = "ffprobe")` runs the programs it names, which the machine must have; each method gives a `VideoError` with the program's own message when one fails or is missing.

- `info(path)`: a `VideoInfo` of the first video stream (`width`, `height`, `fps`, `frames` when known, `seconds`, `codec`, `hasAudio`).
- `eachFrame(path, every, fps, start, limit, size, gray) { index, image -> more }` decodes frames one at a time as `Image`s through a pipe, without holding the video in memory; the lambda returns `false` to stop. `frames(...)` collects them, `frameAt(path, seconds)` gives one.
- `audio(path, rate, channels)`: the sound track as an `Audio`.
- `write(path, frames, fps)`: `Image`s of one size encoded in the format the extension names (H.264 in YUV 4:2:0 for `.mp4`).

*Status (17.14): implemented in Dovy under `src/std/image/`, `src/std/audio/` and `src/std/video/`. Tested by `run/image_codecs.dovy` (PNG of every kind and baseline JPEG against PIL's pixels, round trips, resizing, tensors), `run/audio_codecs.dovy` (WAV of every sample format and FLAC written by ffmpeg, read to the same samples; WAV and FLAC round trips; STFT against NumPy, its inverse, mel filters, resampling) and `run/video_ffmpeg.dovy` (errors without ffmpeg) in every build and the interpreter. Reading and writing real videos was checked against ffmpeg 6 by hand, since the suite does not assume ffmpeg is installed. Not yet: progressive JPEG, JPEG and other formats written, `ffmpeg` as a library rather than a program.*

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
