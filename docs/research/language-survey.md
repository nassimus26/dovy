# What newer languages do that Dovy could adopt

Survey of 14 December 2026, started from a Levenshtein-distance chart in which Mk (SIMD 58.4 ms, scalar 271.7 ms), Blood (304.9 ms) and Zig (379.5 ms) ran ahead of C (391.5 ms) and Rust (399.3 ms). It covers speed and everything else: memory models, concurrency, safety, errors, metaprogramming, tooling and build speed. Every idea is checked against what Dovy already specifies (`SPEC.md`, `spec/`, `docs/ai/dovy-essentials.md`, `bench/`); what Dovy already does is listed once at the end and not proposed.

The ranked proposals are in [The proposals, ranked](#the-proposals-ranked). The ones marked **now** are clear wins built in the same change as this survey; the others are rows of the roadmap ([spec/roadmap.md, *Ideas adopted from other languages*](../../spec/roadmap.md#ideas-adopted-from-other-languages)), so a later session can pick them up from the repository alone.

## The chart: what Mk and Blood are, and why they win

**Mk** ([zerodayokay/Mk-Lang](https://github.com/zerodayokay/Mk-Lang), MIT, written in Go, compiles through LLVM) is "a systems programming language for people and AI agents": ownership and borrowing without lifetime annotations, no garbage collector, explicit allocators and arenas passed in, errors as values (`E!T`, `try`, `fail`, `onerr`), structured concurrency through an `Io` capability, a `nosuspend` marker, compile-time code (`const` evaluation with a step budget, `fields` loops, `gen` generators), a simulated world (`std.sim`) with schedule exploration and replay in `mk test`, JSON diagnostics whose fixes are classed `proven` or `compiles`, and compiler queries such as "does this function allocate or suspend". Its std uses SIMD where it pays: SwissTable maps with 16-byte control groups (`pcmpeqb` + `pmovmskb`), a regex prefilter that finds 2 to 4 start bytes with AVX2/AVX-512, SIMD copies in its Huffman decoder. Its build is tuned for speed: std modules loaded lazily, small units coalesced, clang and ThinLTO jobs scheduled largest first, clang's `-cc1` command line reused so the driver never starts, and a whole-build fingerprint so an unchanged build is a lookup.

**Blood** ([jkindrix/blood](https://github.com/jkindrix/blood), MIT/Apache-2.0, self-hosted, LLVM 18) is a one-person research compiler combining five ideas: algebraic effects (from Koka), generational references (from Vale: every heap object carries a generation number, and a reference checks it on use, so use-after-free is caught at run time without a GC or a borrow checker), linear and affine types, multiple dispatch (from Julia) and content-addressed code (from Unison). Its own status table marks effects, memory safety, dispatch and content addressing as partial (effects use `setjmp`/`longjmp`, so no multi-shot or deferred `resume`) and concurrency as not integrated.

**Why they beat C and Rust on that chart.** Neither repository contains the Levenshtein program of the chart, so this is read from the benchmark's rules and the C and Zig programs of the suite it imitates ([bddicken/languages](https://github.com/bddicken/languages), `levenshtein/`). Every program must use Wagner-Fischer with two rows. The C reference copies the current row into the previous one after every row (`for j... prev[j] = curr[j]`) and calls a branching three-way `min`; the Zig program swaps the two rows and uses `@min`, which compiles to `cmov`/`min` instructions, on `u32` cells. That is the whole gap between Zig and C: less memory traffic and no unpredictable branches, not a better compiler. The inner loop carries a dependency (`curr[j]` needs `curr[j-1]`), so no compiler vectorises it as written; Mk's and Blood's scalar times come from the same kind of choices (narrow cells kept in registers, branchless minimum, no copy). Mk's SIMD entry, 4.7 times faster than its scalar one, must change the order of the work: either along anti-diagonals, whose cells do not depend on each other, so 16 `u16` cells go in one AVX2 register, or with the bit-parallel algorithm of Myers and Hyyrö, which computes 64 cells per machine word for strings of up to 64 bytes. Both are things a library or a compiler can do for the programmer.

Dovy's own Levenshtein program is in [`bench/general/levenshtein`](../../bench/general/levenshtein), written as the C reference of the suite is, in the nine languages of `bench/`; where it lands is recorded in `bench/results/HISTORY.md`.

## The languages

| Language | What it is | Ideas worth taking |
|---|---|---|
| Mk | Systems language for people and agents (above) | Effect queries (`nosuspend`, "allocates?"), proven/compiles fix classes, SIMD in the std's maps and searches, build fingerprint and job ordering |
| Blood | Research compiler (above) | Generational references, linear types, content-addressed code |
| Zig | C replacement with `comptime` | Error return traces, explicit allocators, `@Vector`, `@min`/`@max`, build modes, incremental compilation that patches the binary in place, cross-compilation built in |
| Mojo | Python superset for AI hardware | Parametric SIMD width, `vectorize`/`parallelize` helpers, autotuning, ownership conventions (`borrowed`, `inout`, `owned`) |
| Odin | Data-oriented C alternative | `#soa` arrays, implicit `context` (allocator, logger), array programming and swizzles |
| Jai | Data-oriented game language | Structure-of-arrays layout, arbitrary compile-time execution including the build itself |
| Hare | Small C successor | Simplicity, tagged unions for errors; nothing Dovy lacks |
| Vale | Region-based safety | Generational references, region borrowing (`pure` blocks freeze a region, removing checks) |
| Roc | Pure functional, platform/application split | In-place updates of unique values (Perceus), effects confined to the platform |
| Koka | Effect types and handlers | Row-polymorphic effect types, Perceus reference counting with reuse, FBIP |
| Lobster | Game scripting language | Compile-time removal of most reference-count operations |
| Austral | Linear types and capabilities | Linear types for resources, capability-based security |
| Hylo (Val) | Mutable value semantics | Values, `inout`, projections instead of references |
| Pony | Actors with reference capabilities | Data-race freedom by type, per-actor GC |
| Nim | Python-looking systems language | ORC (RC plus cycle collector), effect tracking (`raises`, `noSideEffect`), macros |
| Crystal | Ruby-looking, compiled | Whole-program type inference, fibers |
| V | Simple, fast compile | Fast compile, `autofree` (incomplete) |
| Gleam | Typed BEAM language | Exhaustive matching, friendly errors, no exceptions |
| Carbon | C++ successor | Bidirectional C++ interop |
| Swift | Apple's systems language | `~Copyable` and `consuming` parameters, typed throws, `~Escapable` |
| Unison | Content-addressed language | Definitions named by hash: no builds to redo, code shipped to other nodes by hash |

## The proposals, ranked

Ranked by gain for Dovy's users over cost. Gain names what improves; cost is S (a day), M (a week), L (several weeks).

| # | Proposal | From | Gain | Cost | Where |
|---|---|---|---|---|---|
| 1 | `min(a, b, ...)`, `max(a, b, ...)` and `x.clamp(lo, hi)` for any `Ord`, branch-free on numbers | Zig `@min`, Rust, Kotlin `minOf`/`coerceIn`, Mojo | Every DP loop, clamp and bound reads better and compiles to `min`/`cmov`; Dovy had only `list.min()` | S | **now** |
| 2 | `String.byteAt(i): u8`: a byte of the UTF-8 text without copying it | Rust `as_bytes()[i]`, Go `s[i]`, Zig slices | Byte-level parsers and distance functions stop calling `s.bytes()`, which copied the whole string | S | **now** |
| 3 | `String.editDistance(other, limit)` in the prelude: bit-parallel (Myers/Hyyrö) for up to 64 bytes, two-row Wagner-Fischer above, cut off at `limit` | Mk SIMD entry, rapidfuzz, StringZilla | Fuzzy matching and "did you mean" at the speed of the chart's SIMD entry, without the user writing it; the compiler's and `time.zone`'s private copies can call it | S | **now** |
| 4 | Levenshtein in `bench/` in all nine languages | The chart | Dovy's place on the chart's workload, published with the rest | S | **now** |
| 5 | Effect annotations for any function: `@NoAlloc`, `@NoSuspend` (never parks), `@NoFail`, checked by the effects pass that distributed jobs already use, and `dovy check --effects NAME` printing what a function may do and through which call | Mk `nosuspend` and effect queries, Nim `{.raises.}`/`{.noSideEffect.}`, Koka | Hot paths, interrupt handlers, real-time loops and lock holders proven free of allocation and parking; agents and reviewers can ask instead of reading | M | roadmap |
| 6 | Error return traces: in dev builds an `Err` records each `?` it passes through (file, line), and `main`'s error exit and `dovy test` print that trace | Zig | The answer to "where did this error come from" with no exceptions and no cost in release builds | M | roadmap |
| 7 | Linear classes: `@MustConsume` on a class makes the compiler prove that every instance reaches a consuming method (`commit`, `rollback`, `finish`) on every path, `use` included | Austral, Blood, Swift `consuming`, Vale | A transaction never committed, a builder never finished, a reply never sent become compile errors, not run-time leaks | M | roadmap |
| 8 | `collections.Pool<T>` with generational `Handle<T>` (index plus generation): stale handles fail instead of reading reused slots, no reference counts and no cycles | Vale, Blood (in library form), Rust slotmap, game engines | Graphs, ECS and caches with O(1) handles that cannot dangle and need no cycle collector | S | roadmap |
| 9 | Wavefront DP: `std.text` and the numeric package get kernels that walk anti-diagonals in `Simd` lanes (edit distance above 64 bytes, Smith-Waterman, Needleman-Wunsch, DTW); the compiler recognises the two-row Wagner-Fischer loop | Mk SIMD, parasail, StringZilla | 4 to 8 times on sequence-alignment and fuzzy-search workloads | M | roadmap |
| 10 | SIMD inside the std's hot structures: `Map`/`Set` probing with 16-byte control groups (SwissTable), `indexOf`/`split`/`indexOfAny` on strings and bytes with `Simd` | Mk, Rust hashbrown, Go 1.24 maps, StringZilla | Faster maps (Dovy is 0.80x of C on `hashmap`) and text scanning (`logs` is 0.77x of C) | M | roadmap |
| 11 | `@Soa` on a `List` of a `value` type: stored as one array per field, read and written with the same syntax | Jai, Odin `#soa`, Zig `MultiArrayList`, Mojo | Particle systems, columnar data and physics loops vectorise and use cache lines fully | L | roadmap |
| 12 | Fix classes in diagnostics: each suggested fix is `proven` (keeps behaviour, `dovy fix` applies it alone) or `compiles` (changes behaviour, needs a choice), and JSON diagnostics group errors by root cause | Mk | Agents and editors repair code in one round without guessing which fix is safe | S | roadmap |
| 13 | Build speed: a whole-build fingerprint (an unchanged build is a lookup), largest-first job order, reused backend command lines, then in-place patching of the dev binary for a changed function | Mk, Zig incremental | The 0.25 s small build towards C's 0.1 s; a one-function edit rebuilt in milliseconds | M to L | roadmap |
| 14 | Content-addressed functions in the build cache and the cluster: code shipped to nodes and cached by the hash of its definition and dependencies | Unison, Blood | Rolling upgrades and remote execution that never run mismatched code; a cache that survives renames | L | research |
| 15 | Effect handlers (one-shot, on fibers) for user-defined control: generators, transactions, mocking | Koka, OCaml 5, Effekt, Blood | Mostly covered already by fibers, `seq`, context values and test fakes; kept as research | L | research |

## Already in Dovy, so not proposed

- Mutable value semantics (Hylo, Swift): `value` types, copy-on-write collections and `inout` (spec 2, 3, 10.3).
- In-place reuse of unique values and reference-count elision (Koka's Perceus, Roc, Lobster): spec 10.4.
- Cycle collection with reference counting (Nim's ORC): spec 10.12.
- Arenas and memory budgets (Mk, Zig, Odin): spec 10.10.
- Deterministic schedule exploration and replay (Mk's `--explore-schedules`, `--replay-schedule`): `deterministic`, `dovy test --race` and `--schedule` (spec 19.9).
- Structured concurrency with cancellation (Mk scopes, Swift): spec 11.3, 11.4. Uncoloured blocking on fibers (Crystal, Go): spec 11.1.
- Data-race freedom (Pony, Mk loans): what may cross fibers and `shared class` (spec 11.5, 11.6).
- Compile-time evaluation and reflection (Zig, Jai, Mk `gen` and `fields`): spec 13.4, 13.5, `@Derive`.
- Portable SIMD with a target-chosen width (Zig `@Vector`, Mojo `SIMD[type, width]`): `Simd<T, N>`, `Simd<T, auto>`, `lanes` (spec 27.5).
- Implicit context (Odin): context values (spec 11.9). `@MustUse` (Swift, Rust): spec 13.2. Deterministic cleanup and fallible completion (Zig `defer`/`errdefer`, Mk `onerr`): `use`, `Closeable`, `Finish` (spec 9.7).
- Explicit allocation for firmware (Zig, Hare): `@Heap`, `@NoAlloc` on embedded targets (spec 23.8); proposal 5 extends `@NoAlloc` to every target.
- C++ interop (Carbon): already on the roadmap (Phase 11).

## Sources

- Mk: https://github.com/zerodayokay/Mk-Lang (README, `website/src/guide/*.md`, pull request 16)
- Blood: https://github.com/jkindrix/blood (README, `docs/spec/`)
- The benchmark suite the chart imitates: https://github.com/bddicken/languages (`levenshtein/README.md`, `c/`, `zig/`)
- The other languages: their own documentation; Perceus: Reinking, Xie, de Moura and Leijen, *Perceus: Garbage Free Reference Counting with Reuse* (PLDI 2021); Myers, *A fast bit-vector algorithm for approximate string matching* (JACM 1999); Hyyrö, *Explaining and extending the bit-parallel approximate string matching algorithm of Myers* (2001).

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the documentation.
