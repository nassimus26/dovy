# Roadmap

[Back to the index](../SPEC.md)

These estimates are made with the whole specification in view, including the native AI stack and benchmark gates of chapter 27, the built-in conveniences of chapter 24, the native standard library of chapter 17, every tier-1 target and the migration tools. They are estimates, not commitments.

**How they are calibrated.** The estimates are measured, not guessed: Phases 0 and 1 and most of the first two steps of Phase 2, first estimated at 13 to 15 months of work, were done between 2026-12-07 and 2026-12-08, in about 30 hours. That is about 2 hours for what had been estimated as a month. Later phases are counted at 3 hours per former month, because they hold more code that has to be proven under load and failure. Each phase also lists what the pace of writing code does not shorten: hardware to test on, long fault-injection runs, outside users and outside reviews. Those set the dates where they apply, and the estimates are corrected again at the end of each phase.

## Phases

| Phase | Estimate | Deliverable | Done when |
|---|---|---|---|
| 0. Foundation | Done (2026-12-07) | Specification locked (Draft 0.3, done); repository, continuous integration on macOS, Linux and Windows; lexer and parser for the whole grammar; "hello world" through Cranelift | A native binary produced by `dovy build` prints a line on all three operating systems |
| 1. Core language | Done (2026-12-08) | Type checker for the whole language, Cranelift backend, reference counting with its optimizations, fibers and the scheduler, debugger, packages, `dovy test`, formatter, C interop | The conformance suite for chapters 1 to 13 and 25 passes on every native tier-1 target, and a program can be stepped through in an editor |
| 2. Services | 3 to 5 days; the gates need runs on all four benchmark machines | LLVM backend behind the shared backend interface of 21.8, release builds with PGO, and mixed dev builds (dependencies and hot functions through LLVM); portable `Simd`; the benchmark suite and its gates (chapter 27); `io_uring` I/O; standard library for services (chapter 17); built-in conveniences (chapter 24); Python interop; first-party database drivers (PostgreSQL, MySQL and MariaDB, SQLite) and a Kafka client as packages of this repository, built by group (12.6) | The web service of the tour runs from one binary, starts in under 10 ms, and passes its tests in both build modes, and the scalar, numeric, SIMD and web targets of chapter 27 are met |
| 3. Tools and plugins | 1 to 2 days | The language server (`dovy lsp`) and the IDE plugins of 18.5: the IntelliJ platform plugin, for Android Studio and IntelliJ IDEA, and the VS Code extension, each building, running, testing and debugging Dovy through `dovy lsp`, `dovy dap` and the CLI | A Dovy project opens in Android Studio, IntelliJ IDEA and VS Code with diagnostics, completion, navigation and refactorings as you type, and builds, runs, tests and steps through the debugger from the editor |
| 4. Database proof of concept | 2 to 3 weeks, with long simulated fault runs | A database written in Dovy, one core with each data model a module compiled in only when used (relational, documents and key-value, vectors, geospatial, graphs, time series, in any mix) under one transaction model, with hot backups, first on one node, then sharded and replicated across nodes ([First projects](../docs/first-projects/01-sharded-database.md), milestones D1 and D2); the cluster runtime of chapter 29 and replicated state with consensus (29.9), which it is the first user of | One node and a cluster of at least three nodes run serializable transactions that mix relational and document data, over the PostgreSQL protocol, keep their guarantees under the injected crashes and partitions of simulated cluster tests, and lose no committed write when a node is lost; benchmarks for one node and for the cluster are published |
| 5. AI proof of concept: Dovy AI | 2 to 4 weeks to build; a CUDA machine and an Apple GPU to test on | Dovy's own deep-learning stack, written in Dovy and compiled ahead of time, not a wrapper around PyTorch: the MLIR backend of 21.8 with native tensors, fusion and CPU linear algebra; the `gpu` package with `@Kernel` for CUDA and Metal and Dovy's own matrix-product and attention kernels, vendor libraries kept where they are faster; automatic differentiation as a compiled transform and the `ml` package (layers, losses, optimizers, mixed precision, data loading on fibers, safetensors); migration from Python with its porting kit and `compat.py`; the reference models of 27.9 and the genta project rewritten in Dovy and benchmarked against PyTorch | The reference models train to PyTorch's accuracy with a lower step time and a lower peak memory on CPU, CUDA and Metal, genta runs natively with its results matched, and the benchmarks are published with the cases Dovy loses |
| 6. Migration demo | 4 to 7 days, given a real open-source Java service to migrate | `dovy migrate` from Java on a real web service of 20,000 to 50,000 lines: the verification harness of 16.1, the analyses that guide and check each translation, the Java porting kit (16.12) and `compat.java`, with its framework covered by the libraries of chapter 24; the Java bridge (chapter 15), which keeps unmapped Java libraries working and runs the original tests against the migrated service; a second, smaller application on the embedded H2 database migrated with Dovy's own database (Phase 4) in its place | The migrated service passes its original tests, the H2 application passes its tests on Dovy's database, and a benchmark of memory, startup and throughput against the original is published |
| 7. Usable 0.x | 2 to 4 weeks to build; embedded boards to test on; the done-when needs outside teams | WebAssembly targets (`wasm32-wasi`, `wasm32-web`); embedded targets and the `embedded` and `freestanding` profiles (23.8); package registry; Rust interop; JavaScript interop for `wasm32-web`; stable APIs; security review of the runtime and of `crypto` | Outside teams ship services on it, the same package builds for every tier-1 target, and a service runs as a cluster that keeps serving when a node is lost |
| 8. 1.0 | 2 to 4 weeks to build; Vulkan and ROCm hardware; an outside security review and the book | `@Kernel` for Vulkan, WebGPU and ROCm; distributed pipelines and training across machines (chapter 29); migration from PHP and Rust (their porting kits and compatibility libraries); C++ bindings; mobile library targets, with the Gradle plugin that builds Dovy code into Android apps from Android Studio (18.5); complete conformance suite; documentation and a book; long-term-support release | The stability guarantee of chapter 26 begins |

| Milestone | Estimate |
|---|---|
| First native binary | Done (2026-12-07) |
| The whole core language, native, with a debugger | Done (2026-12-08) |
| A real web service on Dovy, at its performance targets | about 1 week (mid-December 2026) |
| The database proof of concept, on one node and on a cluster | about 3 to 4 weeks (early January 2027) |
| One program running across many machines | about 3 to 4 weeks (early January 2027) |
| Public migration demo | about 4 to 5 weeks (January 2027) |
| Native tensors and GPU kernels | about 2 to 3 months (February 2027), with GPUs to test on |
| 1.0, code complete | about 3 to 4 months (March to April 2027) |

The date of 1.0 itself, when the stability guarantee of chapter 26 begins, also depends on outside teams shipping on 0.x and on an outside security review; those take the time they take, and the roadmap will say so rather than shorten them. The estimate is realistic only because the scope is fixed by this specification and the work is ordered so that each phase ends in something usable.

WebAssembly constrains the design from Phase 1: every feature is checked against what WebAssembly can express, even though the target is built in Phase 7. Distribution does the same from now: every feature that moves values between fibers is checked against the transfer rules of [29.3](29-distributed-execution.md#293-what-may-cross-machines), so that it can move them between machines as well.

Two first projects are planned on top of the language: a sharded multi-model database and a rewrite of the genta multi-task AI project ([First projects](../docs/first-projects/README.md)). The database is Dovy's first proof of concept and is a phase of its own, Phase 4: it follows the services of Phase 2 and the tools of Phase 3, whose drivers, I/O and standard library it builds on, and it brings the cluster runtime forward, since running on several nodes is half of what it proves. The AI stack is the second proof of concept and a phase of its own, Phase 5: Dovy AI, a deep-learning stack written in Dovy and benchmarked against PyTorch, with genta rewritten on it as its real-world test. Its first stage, Dovy around PyTorch, can start after Phase 2. The gaps they found (G1 to G11) are now in the specification, each in the phase where it belongs.

## Implementation status

Status of `main` on 2026-12-09, read from the compiler's code, its conformance tests and its commits, not from this specification. ✅ done, 🔄 in progress, ⬜ not started.

**How the percentages are weighted.** Each phase counts in proportion to its share of the work, in the units of the first estimates (Phase 0: 1, Phase 1: 12, Phase 2: 8.7, Phase 3: 0.8, Phase 4: 16.5, Phase 5: 15.3, Phase 6: 5, Phase 7: 11.7, Phase 8: 10; 81 in all; Phase 3 was split out of Phase 2 with the weight of its steps, and Phase 5 out of the old Phases 6 and 7 with the weight of its items). Inside a phase, each step carries the weight shown, which is its share of the phase's effort. A step counts only when it is done: work in progress counts as 0 until it is on `main` with its conformance tests passing, so the figures never run ahead of the code.

**Overall: about 16%** (13 of 81 units of work). Counting the steps in progress by the share of each that is done, about 24% (19.1 of 81).

### Phase 0. Foundation: 100%

| | Item | Weight |
|---|---|---|
| ✅ | Specification locked (Draft 0.3), then audited | 30% |
| ✅ | Repository and continuous integration on six native targets (macOS, Linux and Windows, on x64 and arm64) | 20% |
| ✅ | Lexer and parser for the whole grammar; every example in the specification parses | 30% |
| ✅ | "Hello world" through Cranelift on every native target | 20% |

### Phase 1. Core language: 100%

| | Step | Weight |
|---|---|---|
| ✅ | 1. Type checker for primitives, functions, values and classes; Cranelift backend; `dovy run` | 12% |
| ✅ | 2. Debug information (DWARF, and CodeView with PDB on Windows), stack traces, the debug adapter | 8% |
| ✅ | 3. Enums, `match` with exhaustiveness, nullable types, `Result` and `?`, generics, traits with static and dynamic dispatch, the prelude and `Error` | 14% |
| ✅ | 4. Reference counting with moves; strings, `List`, `Map` and `Set`; weak references; the cycle collector | 14% |
| ✅ | 5. Runtime: fibers, scheduler, I/O, `async`/`await`, channels, `shared class` | 16% |
| ✅ | 6. Packages, imports, the manifest, `dovy test`, `dovy fmt` | 10% |
| ✅ | 7. Annotations, compile-time evaluation and reflection; `@Derive`, `@Data`, `@Builder` | 10% |
| ✅ | 8. C interop; `@Foreign` functions, `Ptr<T>`, `c.Str`, C calls on the carrier's stack, `import c`, system libraries, C callbacks, C function pointers, `@Export`, C libraries with their header, calls from C threads, structs by value (`@Layout(C)`), C enums with enum backing values, variadic C functions, inline C functions through shims, and C libraries from Git, archives, vcpkg and Conan are done, for the host and for other targets (`--target`, with LLVM's tools and the target's sysroot, 23.4) and on Windows with MSVC | 6% |
| ✅ | 9. The rest of the core language, with the checks of the 2026-12-07 design audit. Done: the MIR verifier, the lock proofs of 11.6, guaranteed preemption and work stealing; lambdas, closures, function types and the List operations taking lambdas; extensions; tuples with destructuring; class inheritance; `inout`; lazy and variadic parameters; `main` with arguments and a result; `lazy let`; `some` types; type tests and casts; range patterns with open ends and constants; scripts, files without `main` run with `dovy run` (18.7); `dyn`, with method calls and operators on it; list patterns with `...rest`; the query graph of 21.3 for the front end: `parse`, `items`, `check`, `effects` and `lockOrder`, each with early cut-off and checked against checks from scratch after random edits | 10% |

### Phase 2. Services: 0% (step 1 about 90% done, step 2 about 75% done, step 3 about 75% done, step 4 about 65% done, step 5 about 60% done, step 6 about 55% done, step 7 about 55% done, step 8 about 40% done; about 61% of the phase counting work in progress by its share done)

| | Step | Weight |
|---|---|---|
| 🔄 | 1. LLVM backend behind the shared backend interface; release builds, with the runtime split into components linked only when used and `--size-report` (23.7); mixed dev builds; differential testing; PGO and `--explain`; the queries `mir(instance)` and `object(instance)` of 21.3, and `items` split into `signature`, `resolve` and `layout` per item so a header edit re-checks only its readers. Done: the backend interface with Cranelift behind it; LLVM release builds running the whole conformance suite with the same output and stack traces as dev builds, inlined functions included; one calling convention for both backends, with failures returned instead of unwound; mixed dev builds with `@Optimize` and `[profile.dev] deps = "release"`, the suite passing with the standard library compiled by LLVM; a differential test of random programs, dev against release; `--explain` with inlining and vectorization by source line; PGO from recorded runs (`--pgo record`, `--pgo <path>`); `object(instance)` for dev builds, reusing each unchanged function's machine code between builds; `signature(item)` for free functions, members and fields, so a change of their types re-checks only the bodies that name them; `resolve(item)` for free functions, so adding or removing one re-checks only the bodies that name it; `layout(item)` for fields, so adding, removing or reordering fields re-checks only the bodies that name the type or its fields; `--size-report` by package, runtime component and function with why each is reachable, and `size-budget`; runtime components left out when the program cannot reach them (preemption without fibers, the cycle collector without cyclic types), hello world's code from 14 KB to 5.3 KB; `--timings` by phase, which shows lowering at 2% of a dev build and linking near half, so `mir(instance)` waits for lowering to matter; the reference MIR interpreter (`dovy interpret`), checking every memory access, with fibers under a deterministic scheduler on virtual time and seeded random schedules, agreeing with dev builds on every conformance program but those calling C, and on random programs. the checks, reference-count operations and allocations left in loops, in the `--explain` report and as the `perf-hot-loop` lint for `@Hot` functions and the loops a profile says are hot; profiles that reach internal functions. About 90% of this step is done; left: `mir(instance)`, waiting on measurement | 20% |
| 🔄 | 2. `Simd<T, N>`, with `f16` and `bf16` lanes and the half-precision types, and the benchmark suite with its gates; the first published comparison, one application written in Python, Rust and Dovy. Done: `f16` and `bf16` in every build mode and the interpreter, computed in `f32` and rounded once, with constants folded alike and shortest round-trip printing; defaults on type parameters and the operator traits, which `Simd` needs; compile-time integer parameters (`N: Int`) and `Array<T, N>` (2.8), which give `Simd` its lane count; the operator traits implemented by the primitive types, so `Simd` can be written once for every lane type; `Simd<T, N>` and `Mask<N>` with loads and stores, masked tails, arithmetic, `fma`, `min`, `max`, reductions and comparisons, written out lane by lane so that release builds use vector instructions (27.5). The benchmark suite: `bench/manifest.toml`, `dovy bench-gate` with the 27.2 targets and the Mann-Whitney regression gate, five benchmarks with C references, and `x.sqrt()`; the first numbers missed every target (2.3x to 7.4x the reference); after the first round of fixes (acyclic `let` classes, inline counting, borrowed fields, constructors in place, unchecked element addresses, whole-vector loads, one exit per function, a pool of small blocks per worker, `@Inline`/`@NoInline`/`@Cold` in release builds) they are 0.93x to 1.28x, with the `Simd` dot product at 1.28x; the vector type in MIR, which LLVM keeps whole and the other backends work on lane by lane, brings the `Simd` dot product to 0.88x to 1.00x, so the SIMD and numeric suites meet their targets; list elements read from a borrowed list are borrowed and its count read once, n-body 1.25x to 1.13x. Since then: `auto` width (16, 32 or 64 bytes by `--cpu`), `list.lanes` with masked tails, bitwise operators and comparisons as operators, a scalar on either side (`v * 2.0`, `2.0 * v`, through traits implemented in `extend` blocks), `gather`, `scatter`, `shuffle`, lane conversions and `dotAccumulate`, and a second SIMD benchmark, the `clampAll` of 27.5, from 6.5x its reference to 0.79x (vector stores, and `lanes` loops that store their own lanes no longer copy the list). Then the `autovec` suite of plain loops (14.5): loops that write a list with `set` make it unique once before the loop, `saxpy` from 3.4x to 1.02x; `sum += x` over `Int` vectorizes by blocks with its overflow check kept exact, 1.61x to 1.15x. Left: `dotAccumulate` as one VNNI or SDOT instruction, the last 10% of the checked `Int` sum and the other reductions, the rest of the suites and the managed-stack comparisons, the gate machines, and closing the measured gaps | 10% |
| 🔄 | 3. Native standard library core: Unicode, regex, numbers, date and time, I/O, networking; durable files, views of bytes, `SeqLock` and memory budgets (17.10); the full collection set of 28.3 (recency, enum, identity and weak maps, `BiMap`, `MultiSet`, `Table`, ranges, tries, sketches, sorted navigation); `fs.walk`, sockets on Windows, and `BigInt` number theory with fast multiplication (14.4, 17.10). Done: standard packages written in Dovy under `std/`, compiled into `dovy` and added to a program by its imports; the string API of 17.4 written in Dovy over four byte operations of the compiler, with `StringBuilder`, `StrIndex`, grapheme clusters and number parsing in literal syntax; `Char` conversions checked against the scalar values; the wall clock; `Duration` arithmetic and the `time` package's `Instant`, `Date`, `Time`, `DateTime` and `Period` with ISO 8601 text (2.3, 17.6); full Unicode case mapping and folding, the four normalization forms and grapheme clusters, from tables generated out of the Unicode Character Database; regular expressions in the RE2 syntax with linear-time matching, literal patterns checked at compile time; `BigInt` and `Decimal` in the `math` package; files and directories in the `fs` package (whole-file text, lines, append, information, rename, removal, directories with their parents, listings, `IoError` with portable kinds), each operation parking only its fiber; open files (`fs.File`: chunks and lines, writing, positional reads and writes, `sync`, `syncData` and `fs.syncDir`, and `File.create`, which replaces its target only when `finish()` succeeds); time zones from the embedded IANA database with `ZonedDateTime`, gaps and overlaps resolved by `ambiguous`, and the system's zone; formatting and parsing with CLDR patterns in seven locales of the new `i18n` package; zone names and patterns written as literals checked at compile time; `Duration.parse`; networking in the `net` package (TCP and Unix stream sockets, listeners, UDP, name resolution), each socket operation parking only its fiber on a kqueue or epoll poller, with `timeout` and cancellation reaching a fiber that waits on a socket; `Bytes` and `ByteBuffer`, with integers in either byte order, read and written by files and sockets; direct I/O and `File.allocate`; memory budgets (`memory.Budget`) with leases. the collections of 28.3 (queues, keyed, sorted, recency, enum, identity and range collections, a trie, sketches, persistent collections) and the `sync` package of 28.4. About 75% of this step is done; left: `fs.walk`, sockets on Windows, `BigInt` number theory, the rest of 17.10 (views of bytes, reading into buffers, huge pages, `memory.stats()`), `SeqLock`, weak maps, `SmallList`, `Cache`, collection literals for the new types, live sorted views and lock-free concurrent collections | 14% |
| 🔄 | 4. `crypto` first, with certificates parsed apart from validation, the algorithm registry, `encoding.der` and key stores (17.11); TLS with its session open to inspection and `tls.observe`; DNS record queries; HTTP/1.1, HTTP/2, then HTTP/3. Done: HTTP/1.1 written in Dovy, with a router, a server on worker fibers with keep-alive and chunked bodies, and a client; `shared` function types for handlers shared between fibers; the `crypto` package over AWS-LC (digests, HMAC, HKDF, AEAD, X25519, signatures); TLS 1.3 written in Dovy, client and server, with X.509 chain and name checks; HTTPS in the server and client; WebSocket, plain and over TLS; HTTP/2 with HPACK, server and client; server-sent events; middleware and JSON bodies. About 65% of this step is done; left: the reading side of 17.11 (`Certificate.parse` as a description apart from `x509.verify`, `crypto.algorithms`, `encoding.der`, `crypto.keystore`, `TlsSession` and `tls.observe`), `net.dns` record queries, TLS 1.2 and the hybrid post-quantum exchange, HTTP/2 streams on their own fibers and pooled client connections, HTTP/3 over QUIC | 12% |
| 🔄 | 5. Data formats, `json` first, validation, configuration, dependency injection with profiles, conditions, scopes and lifecycle (24.4). Done: JSON, TOML, YAML, CSV and XML with derived decoding and encoding over compile-time reflection (`T.construct`, `T.variants`, annotations); validation constraints checked by every decoder; layered configuration with profiles and sources named in errors; `@Component` and `wire<T>()` resolved at compile time. About 60% of this step is done; left: injection profiles, conditions, the request and fiber scopes, `Lazy<T>`, lifecycle hooks and qualifiers | 8% |
| 🔄 | 6. Controllers, typed clients, checked SQL, migrations, repositories, with queries derived from method names and object mapping with relations checked at compile time; the repository family of 24.6, with `data`'s shared traits and name parser and the relational kind (24.6). Done: controllers with routes and parameters bound and checked at compile time, typed HTTP clients from traits (24.5); the `sql` package with its driver trait, an in-memory database written in Dovy, transactions and migrations; repositories with CRUD, `@Query` with checked parameters, and queries derived from method names with fields, types and results checked at compile time (24.6). About 55% of this step is done; left: relations and object mapping, `@Transactional`, SQL checked against the migrations, paging, the `dovy db` commands | 12% |
| 🔄 | 7. Caching, scheduling, resilience, observability, events. Done: `retry`, timeouts, circuit breakers, rate limiters and bulkheads; cron expressions and a scheduler; a shared cache with bounds, expiry and statistics; logging, Prometheus metrics and tracing with `traceparent`; topics of events. About 55% of this step is done; left: the annotation forms (`@Cached`, `@Every`, `@Retry` and the rest, which wait on annotations that wrap a function), events published without waiting, context that crosses fibers, a test clock and OpenTelemetry export | 5% |
| 🔄 | 8. Python interop. Done: `import py "module" as name`, which binds the module as `dyn`, imports it on first use, and forwards member access, calls, indexing and operators to Python; the `python` package, written in Dovy over CPython's C API, with `module`, `eval`, `exec`, `PyObject` returning `Result<_, PyError>` (keyword arguments through `callWith`) and `PyError` carrying the type, message and traceback; conversions of `int`, `float`, `bool`, `str`, `bytes` and `None` to Dovy values, and of Dovy's scalars, `Bytes`, lists and `String`-keyed maps to Python; Python linked only into programs that use it, from `python3-config --embed` (3.12 or newer); fibers take turns on the interpreter through a `shared` lock, pinned to their carrier while they hold the interpreter lock. About 40% of this step is done; left: `BigInt`, `as` conversions of containers, named arguments and `use` through `dyn`, iterators, zero-copy buffers, `Result` from `dyn` calls, the dedicated interpreter thread and free-threaded builds, `[python-dependencies]` with the private environment, and extension modules from `@Export` | 7% |
| ⬜ | 9. First-party packages in this repository, outside the core: database drivers for PostgreSQL and MySQL/MariaDB written in Dovy over their wire protocols (TLS, authentication, prepared statements, pipelining, pooling, `LISTEN`/`NOTIFY`, binary formats), SQLite through C interop, each implementing the `sql.Driver` trait of 24.6; a Kafka client wrapping librdkafka through C interop (producer with idempotence and transactions, consumer groups, admin), with fibers instead of callbacks; workspace groups and `dovy build --group`, and `build.sh`, which builds the compiler (`core`) and any group (12.6); the bill of materials, provenance and signing of 18.12, and the `keystore-java` package (17.11) | 12% |

### Phase 3. Tools and plugins: 0% (step 1 about 95% done, step 2 about 85% done, step 3 about 90% done; about 92% of the phase counting work in progress by its share done)

| | Step | Weight |
|---|---|---|
| 🔄 | 1. Language server. Done: `dovy lsp` over stdio, answering from the incremental check of each project with the editor's unsaved text: diagnostics as you type, hover, definition, type definition, implementations, references and highlights, rename, completion of members and names in scope, signature help, document and workspace symbols, formatting, inlay hints and semantic tokens, with UTF-16 or UTF-8 positions; quick fixes and code actions from the checker's help and the lints; lints as you type with `@Suppress`; completion of imports, named arguments, missing `match` arms and annotation arguments; call and type hierarchies; refactorings to write an inferred type, extract and inline a variable and extract a function; test code and files under `tests/` checked as `dovy test` does; files created, changed or deleted on disk. About 85% of this step is done; left: change signature, inline function, the generated-code view of `@Derive`, the migration-source view, and the lints that need whole-program analysis | 60% |
| 🔄 | 2. The IntelliJ platform plugin for Android Studio and IntelliJ IDEA: highlighting, the language server, build, run, test and debug configurations (18.5). Done: `editors/intellij`, built with the Gradle IntelliJ Platform plugin against Android Studio 2026.1 and compatible by the plugin verifier; the `.dovy` file type and icon, highlighting from the TextMate grammar shared with VS Code, brace matching, commenting; `dovy lsp` through the platform's LSP client; run configurations for `run`, `build`, `test` and `check` from context and from gutter icons on `main` and each `test`, errors linked to their lines; debugging through `dovy dap` with a DAP client of the plugin's own (breakpoints with conditions, stepping, threads, variables, evaluation); a settings page for `dovy` and `lldb-dap`; tests in a headless IDE and against `dovy dap`. About 85% of this step is done; left: the lexer generated from chapter 22, test results as a tree, the new-project wizard, dependencies as libraries, toolchain download, fibers as threads, publishing | 30% |
| 🔄 | 3. The VS Code extension: highlighting, the language server, the debug adapter, and tasks to build, run and test (18.5). Done: `editors/vscode`, packaged as a `.vsix`; the shared TextMate grammar (checked through VS Code's TextMate engine) and language configuration; `dovy lsp` through `vscode-languageclient`; the `dovy` debug type over `dovy dap`; tasks for build, run, test and check with a problem matcher; `editors/test/lsp-roundtrip.mjs`, which drives `dovy lsp` as an editor does. About 90% of this step is done; left: a test inside a running VS Code, and publishing to the Marketplace and Open VSX | 10% |

### Phase 4. Database proof of concept: 0%

| | Item | Weight |
|---|---|---|
| ⬜ | The cluster runtime: membership, transport, remote tasks, `Remote<T>` and channels across machines, the transfer checks, the cluster manifest and `dovy cluster check`, custom placement, simulated clusters and disks in tests (29.2 to 29.8, 29.11, 19.9) | 20% |
| ⬜ | Replicated state and leases with consensus at database scale: `cluster.consensus`, Raft groups by the thousand on one node, batched and pipelined (29.9) | 9% |
| ⬜ | D1 core: write-ahead log on durable files, MVCC, pages and compaction, serializable snapshot transactions, the catalog and the module interface every data model plugs into, so a build links only the models it uses | 23% |
| ⬜ | D1 relational, documents and key-value: a SQL subset with joins and secondary indexes, document queries and indexes on paths, the PostgreSQL wire protocol (so the drivers of Phase 2 and existing tools connect), and an embedded mode | 12% |
| ⬜ | D1 further models on the same core and transactions: vectors (exact and HNSW, filtered search), geospatial (cell ids and R-tree), graphs (adjacency indexes, pattern queries) and time series (columnar chunks, downsampling, retention), mixable in one transaction and one query | 14% |
| ⬜ | D2, the cluster module: range sharding, Raft per range, serializable transactions across ranges and nodes, range moves, gateway nodes, distributed query execution | 13% |
| ⬜ | Hot backup and restore: online snapshots that never block, continuous log archiving with point-in-time recovery, incremental backups, scheduled backups with retention and alerts, cluster backups consistent at one timestamp, to disk and object storage; restore of a database, a cluster or one table in one command, verified in tests | 5% |
| ⬜ | Simulated cluster tests with injected crashes, partitions and disk faults, replayable from a seed; benchmarks for one node and for the cluster, published; the database's own documentation in `db/docs/`, under CC BY-NC-SA 4.0 like the specification | 4% |

### Phase 5. AI proof of concept: Dovy AI: 0%

Dovy AI is the second proof of concept, for the AI half as the database is for the systems half: a deep-learning stack written in Dovy, not a binding to PyTorch. It can be built alongside Phase 4, since neither needs the other.

| | Item | Weight |
|---|---|---|
| ⬜ | The MLIR backend (the `dovy.tensor` and `dovy.kernel` dialects, the toolchain component); native tensors with fusion (horizontal fusion included), ragged tensors and CPU linear algebra through it, with Dovy's own SIMD matrix-product kernels | 26% |
| ⬜ | The `gpu` package: `@Kernel` for CUDA and Metal through MLIR; Dovy's own matrix-product, attention and normalization kernels, fused with what surrounds them; bindings to cuBLAS, cuDNN and Metal Performance Shaders, used where they are faster | 22% |
| ⬜ | Automatic differentiation with reusable pullbacks and `jacobian` as a compiled transform (27.8), and the `ml` package: layers, losses, optimizers, mixed precision, data loading on fibers, checkpoints in safetensors; per-task gradients for multi-task training (G10) | 22% |
| ⬜ | Training memory and a faster backward pass (27.8): only what the backward pass reads is kept, recomputation chosen by the compiler under a memory budget, one storage plan per step with no allocation, updates in place where proven safe, the optimizer applied inside the backward pass, no gradients for frozen values, fused backward kernels | 8% |
| ⬜ | Migration from Python: profiling, its porting kit and `compat.py`, with the PyTorch API mapped to `ml` | 8% |
| ⬜ | Benchmark against PyTorch: the multilayer perceptron, convolutional image classifier and small transformer language model of the AI suite (27.9), migrated from their PyTorch originals and trained to the same accuracy; step time, images or tokens per second, time to the first step, peak memory and the largest batch that fits, on CPU, CUDA and Metal; published with the cases Dovy loses | 6% |
| ⬜ | genta rewritten in Dovy ([First projects](../docs/first-projects/02-genta-rewrite.md)), training and inference native, its results matched, its step time measured against the PyTorch original | 8% |

### Phase 6. Migration demo: 0%

| | Item | Weight |
|---|---|---|
| ⬜ | The verification harness of 16.1: original tests run through the Java bridge against the migrated program, differential runs in a controlled environment, the coverage floor, the report | 30% |
| ⬜ | The index and the analyses of 16.3, the model step with its checks, retries and fallback to the bridge (16.2) | 15% |
| ⬜ | The Java porting kit (16.12) and `compat.java`, with Spring Boot, JPA, Jackson and JUnit covered by the libraries of chapter 24 | 15% |
| ⬜ | A real Java service of 20,000 to 50,000 lines migrated, its tests passing | 20% |
| ⬜ | A Java application on the embedded H2 database migrated with H2 replaced by Dovy's database in its embedded mode (Phase 4): H2's SQL dialect and JDBC calls mapped to the `sql` package, the schema and its data carried over by `dovy migrate`, the tests passing on the new database | 10% |
| ⬜ | Benchmark of memory, startup and throughput against the original, published | 10% |

### Phase 7. Usable 0.x: 0%

| | Item | Weight |
|---|---|---|
| ⬜ | WebAssembly targets (`wasm32-wasi`, `wasm32-web`) | 31% |
| ⬜ | Rust interop, and JavaScript interop for `wasm32-web` | 19% |
| ⬜ | Package registry | 12% |
| ⬜ | Stable APIs; security review of the runtime and of `crypto` | 21% |
| ⬜ | Embedded: the `embedded` and `freestanding` profiles, the Cortex-M and RISC-V targets, `@Interrupt`, `Volatile<T>`, `@NoAlloc`, `dovy bind svd`, flashing, on-board and emulated tests (23.8) | 17% |

### Phase 8. 1.0: 0%

| | Item | Weight |
|---|---|---|
| ⬜ | `@Kernel` for Vulkan, WebGPU and ROCm; the GPU, training and inference targets met on every backend | 25% |
| ⬜ | Migration from PHP and from Rust: their porting kits and compatibility libraries | 12% |
| ⬜ | C++ bindings and mobile library targets, with the Android Gradle plugin (18.5) | 17% |
| ⬜ | Complete conformance suite | 17% |
| ⬜ | Documentation, a book, and the long-term-support release | 21% |
| ⬜ | Distributed pipelines, sharded tensors and training across machines, and the cluster performance targets (29.10, 29.13) | 8% |

## Phase 1 in order

Each step ends with conformance tests that run in both build modes once the second backend exists.

1. Type checker for primitives, functions, values and classes; Cranelift backend; `dovy run`.
2. Debug information and the debug adapter. Everything after this step is debuggable as it is written.
3. Enums, `match`, nullable types, `Result`, generics, traits.
4. Reference counting with its optimizations; strings and collections; cycle handling.
5. Runtime: fibers, scheduler, I/O, `async`/`await`, channels, `shared class`.
6. Packages, imports, the manifest, `dovy test`, `dovy fmt`.
7. Annotations, compile-time evaluation and reflection; `@Derive`, `@Data`, `@Builder`.
8. C interop.
9. The rest of the core language that steps 1 to 4 left out: lambdas and closures, extension functions and `extend`, tuples and function types, class inheritance, `inout`, `lazy` and variadic parameters, `main` with arguments or a result, `lazy let`, `some` and `dyn` types, and the remaining patterns (tuples, lists, type tests); and the checks and runtime work added by the design audit of 2026-12-07: the MIR verifier, the parking and lock-order proofs of 11.6, guaranteed preemption points and work stealing (11.1), and the query graph of 21.3.

## Phase 2 in order

1. The backend interface of [21.8](21-implementation.md#the-backend-interface), with Cranelift moved behind it; the LLVM backend and release builds; mixed dev builds, with dependencies and hot functions compiled by LLVM; differential testing against Cranelift and the reference MIR interpreter; PGO and the `--explain` report.
2. `Simd<T, N>`, with the half-precision types `f16` and `bf16` (25.9), and the benchmark suite with its gates, running on every merge from here on. Its first public result is one application written in Python, Rust and Dovy, compared on speed, memory, startup, build time and length of code, with every number reproducible from the repository.
3. Native standard library core: Unicode, regex, numbers, date and time, I/O, networking; durable files, views of bytes, `SeqLock` and memory budgets (17.10, 28.4); the full collection set of 28.3.
4. The `crypto` module over the audited cryptography library, usable on its own before TLS, with what a tool needs to read certificates, keys and algorithms it does not trust (17.11); then TLS, with its session open to inspection, and DNS record queries; HTTP/1.1 and HTTP/2, then HTTP/3.
5. Data formats, validation, configuration, dependency injection.
6. Controllers, typed clients, checked SQL, migrations, repositories, with queries derived from method names and object mapping with relations checked at compile time (24.6).
7. Caching, scheduling, resilience, observability, events.
8. Python interop.
9. First-party packages, outside the core but in this repository, and the bill of materials, provenance and signing of 18.12: the PostgreSQL and MySQL/MariaDB drivers written in Dovy, SQLite through C, and the Kafka client over librdkafka's C API (the Rust and C++ clients are themselves wrappers of it, so Dovy binds the C library directly). They come before Phase 4 and Phase 6 because the database speaks the PostgreSQL protocol and the migrated service talks to a real database. Workspace groups (12.6) and `build.sh` let one repository build only the core, only the drivers, only Kafka, only the database, or everything.

## Phase 3 in order

1. Language server: `dovy lsp`, answering from the incremental check of each project with the editor's unsaved text.
2. The IntelliJ platform plugin (18.5), so Android Studio and IntelliJ IDEA build, run, test and debug Dovy through `dovy lsp`, `dovy dap` and the CLI. The Gradle plugin that builds Dovy code into Android apps needs the Android targets, so it comes with the mobile library targets of Phase 8.
3. The VS Code extension, a client of the same language server and debug adapter.

## Phase 4 in order

1. D1 core on one node: the write-ahead log, MVCC and compaction, and the module interface, so each data model is compiled in only when the program or the server's features use it.
2. D1 relational, documents and key-value: the SQL subset, document queries, the PostgreSQL protocol and the embedded mode; tested with the Phase 2 drivers and `psql`. Then hot backup and point-in-time recovery.
3. D1 vectors, geospatial, graphs and time series, each a module, mixable in one transaction.
4. The cluster runtime of chapter 29, with the database's node-to-node traffic as its acceptance workload.
5. Replicated state and consensus (29.9), built together with the database's Raft layer.
6. D2, the cluster module: sharding, transactions across ranges and nodes, range moves, distributed queries, backups consistent across nodes.
7. Simulated cluster tests with faults, then the published benchmarks.

## Main risks

| # | Risk | Mitigation |
|---|---|---|
| 1 | Cycles in shared, migrated object graphs ([Q5](decisions.md#q5)) may force a concurrent collector into the compatibility runtime | Measure on the database of Phase 4 and the migrated service of Phase 6 before designing it |
| 2 | Three backends that must agree; every difference is a bug users will hit | One MIR and one backend interface, all semantics decided before code generation, the conformance suite in both build modes, differential testing and fuzzing judged by the reference MIR interpreter, and stated tolerances for tensor and kernel results |
| 3 | Migration fidelity for frameworks built on runtime reflection, and translations by models that vary in quality | GraalVM reachability metadata and Spring's ahead-of-time output make reflection explicit before translation; interop first, then mapped frameworks, one at a time; nothing a model writes is kept unless the original tests and the differential runs of 16.1 accept it |
| 4 | The per-object lock of `shared class` allows deadlock ([Q4](decisions.md#q4)) | Deadlock detection in the runtime and the test scheduler; lock-free types in `sync` |
| 5 | Scope: the full feature list is several years of work | Each phase ends in something that can be shown; later phases are cut before earlier ones are diluted |
| 6 | Performance targets not met | They are release gates (chapter 27): the suite runs on every merge from Phase 2, a regression is fixed before more work lands, and results are published with the losses |
| 7 | An existing, well-funded language in the same space | The differentiators are verified automatic migration and a database that shows the systems half, and an AI stack measured against PyTorch; Phases 4 to 6 prove them early |
| 8 | Chapter 24 and the native standard library are as large as the compiler | They are written in Dovy, so they also test the language; Phase 2 ships the minimum a service needs and the rest follows in Phase 7 |
| 9 | GPU vendors differ and move fast | Heavy operations call the vendor libraries; one kernel language compiled through MLIR; CUDA and Metal first, Vulkan, WebGPU and ROCm next |
| 10 | Automatic differentiation across control flow and mutation is hard to get right | A transform on the MIR with derivatives checked against finite differences on every operation in the conformance suite; `@Derivative` for the cases it handles badly |
| 11 | Distributed programs fail in ways a test on one machine never shows | Whole clusters simulated deterministically in `dovy test`, with injected faults and replayable seeds; no distributed garbage collection or distributed locks to get wrong (29.14); the consensus module tested against partitions and crashes before it is called stable |
| 12 | LLVM and MLIR are large C++ projects whose interfaces change with each release | One pinned version of each per compiler release, MLIR through its stable C API, upgrades taken together on the release cadence and shipped only if the benchmark gates pass; MLIR fetched only by projects that use tensors or GPUs |

## What is not scheduled

Shapes in tensor types, self-hosting and a browser-side UI framework are research or post-1.0 topics. They are described where relevant so the language does not close the door on them.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
