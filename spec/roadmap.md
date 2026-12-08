# Roadmap

[Back to the index](../SPEC.md)

These estimates are made with the whole specification in view, including the native AI stack and benchmark gates of chapter 27, the built-in conveniences of chapter 24, the native standard library of chapter 17, every tier-1 target and the migration tools. They are estimates, not commitments.

## Assumptions

- **Effort is in months of full-time work.** Part-time work stretches the calendar accordingly.
- **One developer working full-time with Claude**, which is how Dovy is built.
- **Working with Claude** speeds up writing code, tests and documentation substantially. It speeds up design, debugging of the backends and runtime, and performance work much less, and those dominate a compiler's schedule. The estimates assume a gain of about 1.5x over working without it, not more.
- The ranges cover normal surprises. They do not cover a change of scope.

## Phases

| Phase | Estimate | Deliverable | Done when |
|---|---|---|---|
| 0. Foundation | 1 month | Specification locked (Draft 0.3, done); repository, continuous integration on macOS, Linux and Windows; lexer and parser for the whole grammar; "hello world" through Cranelift | A native binary produced by `dovy build` prints a line on all three operating systems |
| 1. Core language | 10 to 14 months | Type checker for the whole language, Cranelift backend, reference counting with its optimizations, fibers and the scheduler, debugger, packages, `dovy test`, formatter, C interop | The conformance suite for chapters 1 to 13 and 25 passes on every native tier-1 target, and a program can be stepped through in an editor |
| 2. Services | 7 to 10 months | LLVM backend behind the shared backend interface of 21.8, release builds with PGO, and mixed dev builds (dependencies and hot functions through LLVM); portable `Simd`; the benchmark suite and its gates (chapter 27); `io_uring` I/O; standard library for services (chapter 17); built-in conveniences (chapter 24); Python interop; language server; the IntelliJ platform plugin, for Android Studio and IntelliJ IDEA (18.5) | The web service of the tour runs from one binary, starts in under 10 ms, and passes its tests in both build modes, and the scalar, numeric, SIMD and web targets of chapter 27 are met |
| 3. Migration demo | 6 to 9 months | `dovy migrate` from Java on a real web service of 20,000 to 50,000 lines, with its framework mapped; the Java bridge (chapter 15), which keeps unmapped Java libraries working in the migrated service | The migrated service passes its original tests, and a benchmark of memory, startup and throughput against the original is published |
| 4. Usable 0.x | 25 to 33 months | WebAssembly targets (`wasm32-wasi`, `wasm32-web`); embedded targets and the `embedded` and `freestanding` profiles (23.8); package registry; the cluster runtime of chapter 29 (remote tasks, objects and channels, the transfer checks, the cluster manifest and its rolling-upgrade check, simulated clusters in tests); migration from Python; Rust interop; JavaScript interop for `wasm32-web`; the MLIR backend of 21.8, with native tensors, fusion and CPU linear algebra through it; the `gpu` package with `@Kernel` for CUDA and Metal through MLIR and bindings to the vendor libraries; stable APIs; security review of the runtime and of `crypto` | Outside teams ship services on it, the same package builds for every tier-1 target, and a service runs as a cluster that keeps serving when a node is lost |
| 5. 1.0 | 16 to 22 months | `@Kernel` for Vulkan, WebGPU and ROCm; automatic differentiation and the `ml` package; distributed pipelines, replicated state and training across machines (chapter 29); GPU, training and inference targets met; migration from PHP and Rust; C++ bindings; mobile library targets, with the Gradle plugin that builds Dovy code into Android apps from Android Studio (18.5); complete conformance suite; documentation and a book; long-term-support release | The stability guarantee of chapter 26 begins |

| Milestone | Estimate |
|---|---|
| First native binary | 1 month (done) |
| A real web service on Dovy, at its performance targets | about 1.5 to 2 years |
| Public migration demo | about 2 to 3 years |
| Native tensors and GPU kernels | about 4 to 5.5 years |
| One program running across many machines | about 4 to 5.5 years |
| 1.0 | about 5.5 to 7.5 years |

For comparison, the languages that reached a stable release in this space each took several years with a full-time team. The estimate is realistic only because the scope is fixed by this specification and the work is ordered so that each phase ends in something usable.

WebAssembly constrains the design from Phase 1: every feature is checked against what WebAssembly can express, even though the target is built in Phase 4. Distribution does the same from now: every feature that moves values between fibers is checked against the transfer rules of [29.3](29-distributed-execution.md#293-what-may-cross-machines), so that it can move them between machines as well.

Two first projects are planned on top of the language: a sharded multi-model database and a rewrite of the genta multi-task AI project ([First projects](../docs/first-projects/README.md)). Neither starts before the phase it depends on is done, and they do not change the order of the phases; their designs list the features each needs and which phase brings them. The gaps they found (G1 to G11) are now in the specification, each in the phase where it belongs.

## Implementation status

Status of `main` on 2026-12-08, read from the compiler's code, its conformance tests and its commits, not from this specification. ✅ done, 🔄 in progress, ⬜ not started.

**How the percentages are weighted.** Each phase counts in proportion to its estimate above, taken at the middle of its range (Phase 0: 1 month, Phase 1: 12, Phase 2: 8.5, Phase 3: 7.5, Phase 4: 29, Phase 5: 19; 77 months in all). Inside a phase, each step carries the weight shown, which is its share of the phase's effort. A step counts only when it is done: work in progress counts as 0 until it is on `main` with its conformance tests passing, so the figures never run ahead of the code.

**Overall: about 17%** (13 of 77 months of estimated work).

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

### Phase 2. Services: 0% (step 1 about 80% done, step 2 about 45% done)

| | Step | Weight |
|---|---|---|
| 🔄 | 1. LLVM backend behind the shared backend interface; release builds, with the runtime split into components linked only when used and `--size-report` (23.7); mixed dev builds; differential testing; PGO and `--explain`; the queries `mir(instance)` and `object(instance)` of 21.3, and `items` split into `signature`, `resolve` and `layout` per item so a header edit re-checks only its readers. Done: the backend interface with Cranelift behind it; LLVM release builds running the whole conformance suite with the same output and stack traces as dev builds, inlined functions included; one calling convention for both backends, with failures returned instead of unwound; mixed dev builds with `@Optimize` and `[profile.dev] deps = "release"`, the suite passing with the standard library compiled by LLVM; a differential test of random programs, dev against release; `--explain` with inlining and vectorization by source line; PGO from recorded runs (`--pgo record`, `--pgo <path>`); `object(instance)` for dev builds, reusing each unchanged function's machine code between builds; `signature(item)` for free functions, members and fields, so a change of their types re-checks only the bodies that name them; `resolve(item)` for free functions, so adding or removing one re-checks only the bodies that name it; `layout(item)` for fields, so adding, removing or reordering fields re-checks only the bodies that name the type or its fields; `--size-report` by package, runtime component and function with why each is reachable, and `size-budget`; runtime components left out when the program cannot reach them (preemption without fibers, the cycle collector without cyclic types), hello world's code from 14 KB to 5.3 KB; `--timings` by phase, which shows lowering at 2% of a dev build and linking near half, so `mir(instance)` waits for lowering to matter; the reference MIR interpreter (`dovy interpret`), checking every memory access, with fibers under a deterministic scheduler on virtual time and seeded random schedules, agreeing with dev builds on every conformance program but those calling C, and on random programs. About 80% of this step is done; left: `mir(instance)`, waiting on measurement, and the checks, reference counting and allocations in loops that `--explain` and the `perf-hot-loop` lint report | 20% |
| 🔄 | 2. `Simd<T, N>`, with `f16` and `bf16` lanes and the half-precision types, and the benchmark suite with its gates; the first published comparison, one application written in Python, Rust and Dovy. Done: `f16` and `bf16` in every build mode and the interpreter, computed in `f32` and rounded once, with constants folded alike and shortest round-trip printing; defaults on type parameters and the operator traits, which `Simd` needs; compile-time integer parameters (`N: Int`) and `Array<T, N>` (2.8), which give `Simd` its lane count; the operator traits implemented by the primitive types, so `Simd` can be written once for every lane type; `Simd<T, N>` and `Mask<N>` with loads and stores, masked tails, arithmetic, `fma`, `min`, `max`, reductions and comparisons, written out lane by lane so that release builds use vector instructions (27.5). The benchmark suite: `bench/manifest.toml`, `dovy bench-gate` with the 27.2 targets and the Mann-Whitney regression gate, five benchmarks with C references, and `x.sqrt()`; the first numbers missed every target (2.3x to 7.4x the reference); after the first round of fixes (acyclic `let` classes, inline counting, borrowed fields, constructors in place, unchecked element addresses, whole-vector loads, one exit per function, a pool of small blocks per worker, `@Inline`/`@NoInline`/`@Cold` in release builds) they are 0.93x to 1.28x, with the `Simd` dot product at 1.28x, the gap that the vector type in MIR closes. Left: the vector type in MIR, `auto` width, `lanes`, the remaining operations, the rest of the suites and the managed-stack comparisons, the gate machines, and closing the measured gaps | 10% |
| ⬜ | 3. Native standard library core: Unicode, regex, numbers, date and time, I/O, networking; durable files, views of bytes, `SeqLock` and memory budgets (17.10); the full collection set of 28.3 (recency, enum, identity and weak maps, `BiMap`, `MultiSet`, `Table`, ranges, tries, sketches, sorted navigation) | 15% |
| ⬜ | 4. TLS; HTTP/1.1, HTTP/2, then HTTP/3 | 12% |
| ⬜ | 5. Data formats, validation, configuration, dependency injection with profiles, conditions, scopes and lifecycle (24.4) | 8% |
| ⬜ | 6. Controllers, typed clients, checked SQL, migrations, repositories, with queries derived from method names and object mapping with relations checked at compile time (24.6) | 12% |
| ⬜ | 7. Caching, scheduling, resilience, observability, events | 6% |
| ⬜ | 8. Python interop | 8% |
| ⬜ | 9. Language server | 6% |
| ⬜ | 10. The IntelliJ platform plugin for Android Studio and IntelliJ IDEA: highlighting, the language server, build, run, test and debug configurations (18.5) | 3% |

### Phase 3. Migration demo: 0%

| | Item | Weight |
|---|---|---|
| ⬜ | `dovy migrate` from Java, with Spring Boot, JPA, Jackson and JUnit mapped | 70% |
| ⬜ | A real Java service of 20,000 to 50,000 lines migrated, its tests passing | 20% |
| ⬜ | Benchmark of memory, startup and throughput against the original, published | 10% |

### Phase 4. Usable 0.x: 0%

| | Item | Weight |
|---|---|---|
| ⬜ | WebAssembly targets (`wasm32-wasi`, `wasm32-web`) | 12% |
| ⬜ | The MLIR backend (the `dovy.tensor` and `dovy.kernel` dialects, the toolchain component); native tensors with fusion (horizontal fusion included), ragged tensors and CPU linear algebra through it | 16% |
| ⬜ | The `gpu` package: `@Kernel` for CUDA and Metal through MLIR, vendor library bindings | 16% |
| ⬜ | Migration from Python | 16% |
| ⬜ | Rust interop, and JavaScript interop for `wasm32-web` | 8% |
| ⬜ | Package registry | 4% |
| ⬜ | Stable APIs; security review of the runtime and of `crypto` | 9% |
| ⬜ | The cluster runtime: membership, transport, remote tasks, `Remote<T>` and channels across machines, the transfer checks, the cluster manifest and `dovy cluster check`, custom placement, simulated clusters and disks in tests (29.2 to 29.8, 29.11, 19.9) | 12% |
| ⬜ | Embedded: the `embedded` and `freestanding` profiles, the Cortex-M and RISC-V targets, `@Interrupt`, `Volatile<T>`, `@NoAlloc`, `dovy bind svd`, flashing, on-board and emulated tests (23.8) | 7% |

### Phase 5. 1.0: 0%

| | Item | Weight |
|---|---|---|
| ⬜ | `@Kernel` for Vulkan, WebGPU and ROCm | 13% |
| ⬜ | Automatic differentiation with reusable pullbacks and `jacobian`, and the `ml` package; GPU, training and inference targets met | 22% |
| ⬜ | Migration from PHP and from Rust | 22% |
| ⬜ | C++ bindings and mobile library targets, with the Android Gradle plugin (18.5) | 9% |
| ⬜ | Complete conformance suite | 9% |
| ⬜ | Documentation, a book, and the long-term-support release | 13% |
| ⬜ | Distributed pipelines, replicated state and leases with consensus at database scale, sharded tensors and training across machines, and the cluster performance targets (29.9, 29.10, 29.13) | 12% |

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
4. TLS over the audited cryptography library; HTTP/1.1 and HTTP/2, then HTTP/3.
5. Data formats, validation, configuration, dependency injection.
6. Controllers, typed clients, checked SQL, migrations, repositories, with queries derived from method names and object mapping with relations checked at compile time (24.6).
7. Caching, scheduling, resilience, observability, events.
8. Python interop.
9. Language server.
10. The IntelliJ platform plugin (18.5), so Android Studio and IntelliJ IDEA build, run, test and debug Dovy through `dovy lsp`, `dovy dap` and the CLI. It is a client of step 9 and adds weeks, not months, so the phase estimate is unchanged.

## Main risks

| # | Risk | Mitigation |
|---|---|---|
| 1 | Cycles in shared, migrated object graphs ([Q5](decisions.md#q5)) may force a concurrent collector into the compatibility runtime | Measure on real projects in Phase 3 before designing it |
| 2 | Three backends that must agree; every difference is a bug users will hit | One MIR and one backend interface, all semantics decided before code generation, the conformance suite in both build modes, differential testing and fuzzing judged by the reference MIR interpreter, and stated tolerances for tensor and kernel results |
| 3 | Migration fidelity for frameworks built on runtime reflection | Interop first, then mapped frameworks, one at a time |
| 4 | The per-object lock of `shared class` allows deadlock ([Q4](decisions.md#q4)) | Deadlock detection in the runtime and the test scheduler; lock-free types in `sync` |
| 5 | Scope: the full feature list is several years of work | Each phase ends in something that can be shown; later phases are cut before earlier ones are diluted |
| 6 | Performance targets not met | They are release gates (chapter 27): the suite runs on every merge from Phase 2, a regression is fixed before more work lands, and results are published with the losses |
| 7 | An existing, well-funded language in the same space | The differentiator is verified automatic migration; Phase 3 exists to prove it early |
| 8 | Chapter 24 and the native standard library are as large as the compiler | They are written in Dovy, so they also test the language; Phase 2 ships the minimum a service needs and the rest follows in Phase 4 |
| 9 | GPU vendors differ and move fast | Heavy operations call the vendor libraries; one kernel language compiled through MLIR; CUDA and Metal first, Vulkan, WebGPU and ROCm next |
| 10 | Automatic differentiation across control flow and mutation is hard to get right | A transform on the MIR with derivatives checked against finite differences on every operation in the conformance suite; `@Derivative` for the cases it handles badly |
| 11 | Distributed programs fail in ways a test on one machine never shows | Whole clusters simulated deterministically in `dovy test`, with injected faults and replayable seeds; no distributed garbage collection or distributed locks to get wrong (29.14); the consensus module tested against partitions and crashes before it is called stable |
| 12 | LLVM and MLIR are large C++ projects whose interfaces change with each release | One pinned version of each per compiler release, MLIR through its stable C API, upgrades taken together on the release cadence and shipped only if the benchmark gates pass; MLIR fetched only by projects that use tensors or GPUs |

## What is not scheduled

Shapes in tensor types, self-hosting and a browser-side UI framework are research or post-1.0 topics. They are described where relevant so the language does not close the door on them.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
