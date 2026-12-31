# Lane 6: Stream, UI, AI and the packages with conditions the compiler proves

Branch `lane6-modern-stream-ui`, on top of `perf-base` (5e66db811). The lane is **not finished**: Stream's broker is done in depth, UI, 3D, hosting, the packages and Dovy-AI in part. "What is left" says what was not touched.

The products of this branch need the compiler of this branch. The one of `perf-base` refuses the `@NoAlloc` marks on Stream's and UI's readers, and proves less.

## Conditions, before and after

`dovy check --facts` on each product's own code. A product's own tests are not counted.

| Product | Proved before | Checked before | Proved now | Checked now |
|---|---|---|---|---|
| `stream/` | 122 | 381 | 488 | 232 |
| `ui/` | 734 | 2681 | 1099 | 2399 |
| `3d/` | 623 | 557 | 640 | 533 |
| `hosting/` | 283 | 339 | 303 | 333 |
| `packages/` | 309 | 795 | 358 | 758 |

A type with a condition adds conditions of its own, so the totals grow. `std` is not listed by the tool, so Dovy-AI has no figure.

Functions marked: 42 marks in Stream and 6 in UI (`@NoAlloc`, `@NoSuspend`, `@NoFail`), none before. `@Suppress("unproved-condition")`: 12, each with its reason beside it. 8 lines with a hand-written `require` or `fail` are gone.

## What was rewritten

**Dovy-Stream**
- `ranges.dovy` (new) names the numbers the broker reads by: `Place`, `BatchSize`, `LastDelta`, `ListenPort`, `AtLeastOne`.
- `wire`, `batch`, `codecs`, `tier` and the log commands of `cluster` read a client's bytes by proved places: each length is tested once, against what is left, so no sum of two lengths can overflow.
- `log`: every index of a partition's lists is proved. The search for a fetch's first batch has the form of the guide.
- `topics`: `Placed` is a placement with as many replica lists as groups. What is loaded of a partition is one object, in place of five lists read by the same index.
- `messages.dovy` is generated. Its generator (`stream/tools/kafka_messages.py`) writes no test whose answer is known and names nothing that is not read. Before the change it gave the committed file byte for byte from Kafka 4.4.0's schemas.
- `dovy-stream`: ports, seconds and partitions are checked where the command line is read.

**Dovy-UI**: `ttf` (what two and four bytes hold, where tables start: 359 checks to 112), `raster` (56 to 35), `damage` (`Drawn`: a display list with one key for each operation), `layer`, `gpuframe`, `files`, `form`; the proven fixes of `dovy fix`.

**Dovy-3D**: `raster` (a pixel's place is checked once, not at each channel), `ply`.

**Dovy-AI** (`std/learn` only): `AtLeastOne`, `Folds`, `Penalty`, and `Pairs` in the metrics.

**Hosting**: a FastCGI record's type is a `RecordType`; four indexes became `first` and `last`.

**Packages**: `flow` and `batch` (`AtLeastOne`, `Command`: all their callers in the repository are proved), `security-kerberos` (keytabs), `keystore-java` (the reader), `kv`, `vector`, `graph`, `timeseries`, `hypermedia`.

`unproved-condition = "deny"` is on in `flags`, `hypermedia` and `timeseries`, whose tests pass with it. The others still have checked conditions.

## API changes

A constant that breaks one of these is now an error when building. A value known only at run time fails as said.

| Where | Was | Is |
|---|---|---|
| `StreamOptions.port` | `Int` | `ListenPort`, 0 to 65535 |
| `StreamOptions.defaultPartitions`, `defaultReplicas` | `Int` | `AtLeastOne` |
| `dovy-stream --listen`, `--cluster`, `--metrics` | a port over 65535 failed later, when binding | "not a port" |
| `dovy-stream --partitions` | took 0 and negative numbers | refuses them |
| `dovy-stream --reassign-after`, `--drain-timeout` | took negative numbers | 0 to 1,000,000,000 seconds |
| `Flows(concurrency)`, `Flows.backfill(most)`, `batch.Job.chunks(size)`, `hypermedia.pageLinks(size)` | `require` with its own message | a condition type: the message is the compiler's |
| `Flow.program(command)`, `runProgram(command)` | `require` in the first, an index failure in the second | `Command`, not empty |
| `learn`: `KMeans(clusters, starts)`, `KFold(folds)`, `RandomForest*(trees)`, `Ridge(alpha)` | failed in `fit` or `split` | fail when the model is made; a NaN `alpha`, let through before, is refused |

`keystore-java`'s internal `Input.need` is now `next`. `GPU_INSTANCE_FLOATS` and `SCENE_VERTEX_FLOATS` are `FloatCount`, still an `Int`.

## The compiler: three small changes, in both compilers

1. What a function, a method or a constant of a type with a condition gives is known in the middle of a sum too, as spec 32.3 says; it was known only once bound to a `let`. Test: `crates/dovy_cli/tests/facts/results.dovy`.
2. `Bytes.readI32` and the like allocate nothing, and `@NoAlloc` now knows it.
3. The runner `dovy test` writes has no unproved condition. With `deny`, no project's tests could be built.

The two compilers print the same facts, byte for byte, for six fact programs and for `stream/broker`, `ui/core`, `3d`, `vector` and `security-kerberos`.

## Compiler gaps, not fixed

1. **A constant without a condition is unknown**, in sums and in tests: `const H: Int = 61` then `fun f(): Int = H - 12` is checked. Give the constant a type with a condition.
2. **A constant in a condition is refused**, though spec 32.1 allows it: `const TOP: Int = 9` then `type P = Int where it in 0..TOP`. So is a literal of 2^62: `where it in 0..4611686018427387904`.
3. **`Bytes.count` is not a place**, so nothing is known of it, not even that it is not negative: `fun f(b: Bytes): Int = b.count - 4` is checked. Hence `sizeOf` in each reader.
4. **Masks and conversions from `u8` say nothing**: `u8(n & 255)` and `Int(bytes[i]) * 256` are checked.
5. **`@Suppress("unproved-condition")` is lost on a method compiled for each type**, and `dovy check` of a library does not list such a method at all, though it is checked when it runs: a method of `class V<T>` that calls `json.decode<T>` and reads `xs[0]`. This keeps `deny` out of `kv`, `vector` and `graph`.
6. **`xs.indices` does not exist on a `List`**, though spec 32.3 gives its facts.
7. `dovy fmt --check stream/broker/src` had not ended after two minutes (`messages.dovy` has 9,500 lines); not looked into.

## Tests

Each in dev and in release, on the base and on this branch, on Linux x86-64.

| Member | Result on the branch |
|---|---|
| `stream/broker`, `stream/server` | 72 and 0 passed |
| `ui/core`, `ui/vulkan`, `ui/d3d12`, `ui/metal`, `ui/examples/tasks`, `ui/targets` | 245, 14, 10, 10, 4 and 0 passed |
| `ui/shell-linux` | 27 passed, **2 failed: the same two fail on the base** (they open a GPU window) |
| `3d`, `3d/ui` | 61 and 17 passed |
| `hosting/serve` | 31 passed |
| `flow`, `flow-web`, `flow-studio`, `batch` | 39, 7, 22 and 7 passed |
| `kv`, `vector`, `graph`, `timeseries`, `hypermedia`, `flags`, `keystore-java`, `security-kerberos` | 5, 3, 2, 2, 3, 3, 5 and 5 passed |

- 116 conformance programs on conditions, contracts, effects and `learn` print what they should (dev build), and the messages of 62 programs that must not compile are those of the base.
- `cargo test --test facts`: 14 passed.
- **Not run:** the whole conformance suite and the other `cargo` tests (the `selfhost_*` ones among them); the Python clients of `stream/tests`; `tests/porting`; `xgboost`, `lightgbm` and `onnxruntime`, whose libraries are not installed here and which were not changed; on the branch, the members that were not changed. The Windows, macOS, iOS and Android shells were only checked.
- The release tests of `flow`, `flow-web`, `flow-studio` and `batch`, and the dev tests of `flow-studio`, ran before the third compiler change; the dev tests of the other three ran again after it.

## Speed

Medians of 9 to 31 alternating rounds of the same `bench` in both trees, release builds, on the shared 4-core container. No whole-program benchmark was run.

| | Median | Best |
|---|---|---|
| Stream: read a fetch request | -29.7% | -29.3% |
| Stream: plan a fetch among 100,000 batches | -14.7% | -17.1% |
| Stream: write a fetch request | +1.0% | +1.2% |
| Stream: split and check batches | +2.5% | +1.1% |
| Stream: retention over 100,000 batches | +2.1% | +1.2% |
| Stream: LZ4 block | **+9.5%** | +1.5% |
| UI: outlines, font parsing | -3.1%, -4.6% | -3.9%, -3.5% |
| UI: kerning, advances, path mask | +0.8%, +0.4%, +0.6% | +0.4%, +0.3%, +0.5% |
| UI: hole of a rounded rectangle | -12.2% | -13.5% |
| 3D: a sphere, 200 x 200 | -0.7% | -0.8% |

**The LZ4 median is over the limit of 3%.** The same source gave -0.3%, -6.0% and -3.4% in three earlier builds, and its best time is within 2%, so where the code lands is the likely cause; that is not proved. Log compaction, look-ups by time and produces to compacted topics use it. `learn`, hosting and the packages were not measured.

## What is left

- **Stream:** the 232 checked are nearly all sums of sizes, offsets, clocks and counters, which nothing bounds. Indexes left: `ids[turn % ids.count]` and `assignReplicas` in `cluster`, three first elements in `server` and `txn`, one in `tier`. Not opened: `groups`, `sasl`, `scram`, `metrics`; no named fact was introduced (a request's rights would be the candidate).
- **A finding, left as it was:** in `Partition.plan`, a read-committed fetch from an offset before the first batch kept can be given that batch even when it starts at or after the last stable offset. Read in the code, not reproduced.
- **UI:** `render` (290), `scene` (158), `layout` (156), `shape` (88), `query` (85), `lazy` (81), `window` (80), `arena` (75) and the smaller modules, and all the shells and GPU backends. Most of their indexes are `arena.column[Int(e)]`: that an element belongs to an arena is about two objects, which a condition cannot say.
- **3D:** most of what is left is that a face's corners are vertices of its mesh, about every element of a list.
- **Dovy-AI:** `std/ml`, `std/tensor` and `std/gpu` were not touched. The `require`s of their kernels could become `requires` clauses; another team is changing those files.
- **Hosting:** `php` (210), `template`, `page`, `site`.
- **Packages:** `flow`'s rows of a database can only be checked when they are read. `gateway`, `geo`, `mcp`, `outbox`, `kafka`, `validators`, `security-ldap`, `security-saml` and the native bindings were read through their facts, not changed.
