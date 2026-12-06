# Decision log

[Back to the index](../SPEC.md)

Decisions made by the project owner. Since Draft 0.3, every decision in the specification is Locked: nothing is Proposed or Open.

| Date | Decision | Chapter |
|---|---|---|
| 2026-12-06 | The language is named Dovy; command `dovy`, extension `.dovy` | [1](01-lexical.md) |
| 2026-12-06 | The language is object-oriented and functional, general purpose, with web and AI as lead domains | [Index](../SPEC.md) |
| 2026-12-06 | Both `value` and `class` exist, with no default kind; the developer chooses | [2](02-types.md) |
| 2026-12-06 | Values are stored inline, guaranteed, with mutable value semantics | [2](02-types.md), [10](10-memory.md) |
| 2026-12-06 | Null operators `??`, `??=`, `?.`, `?[]`; `??` binds tighter than arithmetic | [7](07-expressions.md), [9](09-errors.md) |
| 2026-12-06 | Readability and conciseness are the first goal | [Index](../SPEC.md) |
| 2026-12-06 | Lightweight fibers, with `async`/`await`, and no function colouring | [11](11-concurrency.md) |
| 2026-12-06 | Debugging support is part of the first release | [20](20-debugging.md) |
| 2026-12-06 | Automatic, verified migration from existing languages; the source languages and their order are in chapter 16 | [16](16-migration.md) |
| 2026-12-06 | Easy bindings to libraries written in other languages; the list is in chapter 15 | [15](15-interop.md) |
| 2026-12-06 | The compiler is written in Rust; Cranelift for dev builds, LLVM for release builds | [21](21-implementation.md) |
| 2026-12-06 | Interfaces and abstract classes are merged into one construct, `trait` | [5](05-traits-and-inheritance.md) |
| 2026-12-06 | Operator overloading is included; the language must suit mathematics and AI, and existing numeric libraries must be easy to wrap | [14](14-numerics-and-ai.md) |
| 2026-12-06 | The specification covers a complete modern language and is organized as many files | [Index](../SPEC.md) |
| 2026-12-06 | Programs compile directly to native code for each platform. No bytecode and no virtual machine | [23](23-targets-and-execution.md), [F1](design-foundations.md) |
| 2026-12-06 | WebAssembly is a supported build target | [23](23-targets-and-execution.md), [F3](design-foundations.md) |
| 2026-12-06 | Foundational choices are made explicitly at design level and recorded with their alternatives | [Design foundations](design-foundations.md) |
| 2026-12-06 | Memory is managed by compile-time-optimized reference counting, with a backup collector for cycles. No tracing garbage collector and no borrow checker | [10](10-memory.md), [F8](design-foundations.md) |
| 2026-12-06 | Native builds for every major operating system (macOS, Linux and Windows, on x64 and arm64) and the WebAssembly build (`wasm32-wasi`, `wasm32-web`) are required: all are tier 1 | [23](23-targets-and-execution.md) |
| 2026-12-06 | Every foundation that was Proposed (F2, F4, F5, F7, F12, F13, F16, F18, F19, F22 to F26, F28 to F33, F35, F36, F39) is locked on its recommended choice | [Design foundations](design-foundations.md) |
| 2026-12-06 | Licence: Apache-2.0 (F41). Superseded the same day by the dual licence below | [Design foundations](design-foundations.md) |
| 2026-12-06 | Every open question (Q1 to Q23) is settled on its recommended option | [Settled questions](open-questions.md) |
| 2026-12-06 | Every chapter's details, previously Proposed, are locked as written | All chapters |
| 2026-12-06 | No getter or setter methods: fields are accessed directly, with `get`/`set` properties, field guards and `pub(read) var`. Visibility stays keyword-based, not name-based. `@Data`, `@Builder`, `@Hidden`, `@Key` (identity-based equality and hashing) and `@Derive(Default)` are provided natively; there is no constructor annotation, because the header is the constructor | [4](04-type-members.md), [6](06-visibility.md), [13](13-annotations-and-comptime.md) |
| 2026-12-06 | Built-in conveniences ship with the language, resolved at compile time: validation constraints and `checked`, shared serialization annotations, typed configuration, compile-time dependency injection, HTTP controllers with generated OpenAPI and typed clients, checked SQL with migrations and repositories, caching, scheduling, resilience, observability annotations and in-process events | [24](24-conveniences.md) |
| 2026-12-06 | Language additions: `lazy` parameters, `match` without a subject, patterns in lambda parameters, traits implemented by lambdas, `also` and `run`, `name` and `parse` on enums, `seq` blocks that may park, `check` for validation rules, `isTransient` on errors | [2](02-types.md), [3](03-bindings-and-functions.md), [5](05-traits-and-inheritance.md), [8](08-control-flow.md), [9](09-errors.md) |
| 2026-12-06 | Tooling additions: project templates, `dovy init`, tasks, database commands, code generated from proto, OpenAPI and SQL schemas, "did you mean" suggestions; testing additions: fuzzing, time limits, tags, in-process service tests | [18](18-tooling.md), [19](19-testing.md) |
| 2026-12-06 | Date and time are implemented natively in Dovy, not bound to platform libraries; only the clocks come from the operating system. The IANA time-zone database is embedded by default, with an option to use the system copy. `Period` is added next to `Duration` | [17](17-standard-library.md#176-time) |
| 2026-12-06 | The standard library is native wherever behaviour must match on every target (collections, Unicode, regex, numbers, time, formats, HTTP/1.1, 2 and 3, WebSocket, database protocols, the TLS state machine); audited libraries are compiled in for cryptography, compression, BLAS and SQLite; the host provides only clocks, entropy, files, sockets and optionally time-zone data | [17](17-standard-library.md#178-what-is-written-in-dovy-and-what-is-bound) |
| 2026-12-06 | Cryptographic primitives are never implemented by Dovy: `crypto` wraps one audited library, AWS-LC. Post-quantum ML-KEM and ML-DSA are included, hybrid X25519 + ML-KEM is the TLS default, obsolete algorithms live only in `crypto.legacy`, and a FIPS mode exists | [17](17-standard-library.md#cryptography) |
| 2026-12-06 | Normative semantic rules added: name resolution, subtyping and least upper bounds, inference, evaluation, initialization and destruction order, a happens-before memory model with C++/Rust atomic orderings, the list of undefined behaviour in `unsafe`, C layout guarantees, IEEE 754 floating point with no fast-math by default. The grammar becomes normative, and a conformance suite is part of the specification | [25](25-semantics.md), [22](22-grammar.md) |
| 2026-12-06 | Evolution policy: semantic versioning of the tool, an eight-week release train, editions at most every three years, a source-compatibility guarantee from 1.0, yearly long-term-support releases, a written-proposal process, and a security process | [26](26-evolution.md) |
| 2026-12-06 | Roadmap re-estimated with the full specification in view, for one developer with Claude and for a team of four | [Roadmap](roadmap.md) |
| 2026-12-06 | Licence: MIT or Apache-2.0 at the user's choice, with their standard notice requirements; `NOTICE` holds the copyright line for the Apache side. Everything, the migration tool included, lives in one repository under this licence (F41, Q23) | [26](26-evolution.md#267-licence) |
| 2026-12-06 | `dovy migrate` is also offered as a hosted website and as a self-hosted installation of the same service, running the same open-source tool; uploaded code is used only for its migration | [16](16-migration.md#1611-the-migration-service) |
| 2026-12-06 | Libraries and on-demand loading: besides the static default, a dependency can be linked dynamically or loaded lazily on first use (`link = "dynamic"`, `load = "lazy"`), with no source change. Dovy dynamic libraries are tied to the compiler version by a checked fingerprint. Plugins use versioned `@PluginInterface` traits restricted to boundary types with a fixed layout, loadable across compiler versions, unloadable when unreferenced. On WebAssembly, lazy dependencies become separately fetched modules and plugins are components | [23](23-targets-and-execution.md#239-libraries-dynamic-linking-and-plugins), [12](12-modules-and-packages.md#125-kinds-of-output), F4, F7 |
| 2026-12-06 | Performance is a normative goal: Dovy must be the fastest practical choice for AI, mathematics and web, or it has failed. Per-domain targets against the fastest C, C++ and Rust code and against managed stacks; a benchmark suite on dedicated machines on every merge; a missed target or a regression over 2% blocks a release (F42) | [27](27-performance.md), [Index](../SPEC.md) |
| 2026-12-06 | `Simd<T, N>` is a portable, stable part of `math` from the first release with an LLVM backend, with no incubation stage | [27.5](27-performance.md#275-simd-portable-vectors-first-class-from-the-first-release), [14](14-numerics-and-ai.md) |
| 2026-12-06 | Native tensors, GPU kernels (`@Kernel` for CUDA, ROCm, Metal, Vulkan and WebGPU), direct bindings to vendor GPU and ML libraries, automatic differentiation (`@Differentiable`) and the `ml` package move into 1.0 (F39 revised); shapes in types stay research | [14](14-numerics-and-ai.md), [27](27-performance.md), [17](17-standard-library.md) |
| 2026-12-06 | Release builds add `--pgo auto`, `--layout-opt` and the `--explain` report; bounds checks, overflow checks and reference counting must not remain in hot loops; `io_uring` is the primary Linux I/O backend with zero-copy `Bytes` | [27](27-performance.md), [21](21-implementation.md), [23](23-targets-and-execution.md) |
| 2026-12-06 | Roadmap re-estimated for the native AI stack and the benchmark gates: 1.0 in about 4.75 to 6.5 years solo, 2.25 to 3.25 years with a team of four | [Roadmap](roadmap.md) |
| 2026-12-06 | Collections: costs are normative; `Map` and `Set` stay insertion-ordered (dense entries plus a SIMD-probed index); `SortedMap` is a B-tree; new `SmallList`, `MultiMap`, persistent collections (RRB tree, CHAMP); `Indexed`, `Keyed` and `Buildable` traits; iteration sees a snapshot | [28](28-collections-and-streams.md), [17](17-standard-library.md) |
| 2026-12-06 | Streams: eager pipelines are fused in release builds when their lambdas have no cross-stage effects; `Seq` is the one pull-based stream type for memory and I/O, with backpressure by construction; concurrent stages (`buffer`, `mapConcurrent`, `merge`, time operators); `Broadcast` and `Signal` for push-based streams; `ParSeq` for parallel pipelines; every I/O source is a `Seq` of zero-copy `Bytes` | [28](28-collections-and-streams.md), [8](08-control-flow.md) |
| 2026-12-06 | Grammar 22.8: `<...>` after an identifier is also read as type arguments when the matching `>` is followed by `)` or `,`, so a generic function can be passed with its type arguments: `pipe(json.decodeEach<Event>)` | [22](22-grammar.md#228-disambiguation-rules) |
| 2026-12-06 | Explanations of design decisions do not cite Java or Python; those languages appear only where Dovy migrates from them or binds to them | All chapters |
| 2026-12-06 | Grammar corrections found by the parser: a parameter may be `lazy` (`name: lazy T`); `comptime` may precede `if` and `for`; a line starting with `..`, `..<` or `is` begins a new statement, as one starting with `-` does, because each can begin an expression or a pattern; the example in chapter 9 that put a trailing lambda in a `match` head now uses parentheses, as the head rule requires | [1](01-lexical.md#17-statement-termination), [22](22-grammar.md), [9](09-errors.md) |
| 2026-12-06 | Build layout: a dev build of a project writes its executable to `target/dev/<name>`, and `dovy build file.dovy` writes it to the current directory. Until the bundled linker exists, executables are linked by the platform's linker (`cc`, or `link.exe` on Windows) | [18](18-tooling.md), [23](23-targets-and-execution.md#234-cross-compilation) |
| 2026-12-06 | Semantics settled by the first compiler: a failure prints `error: <message>` and the source location to standard error and exits with status 70; integer `<<` and `>>` fail when the shift amount is negative or at least the width, and do not check lost bits; `x % -1` is 0 for every `x`; a conversion to an integer type fails if the value is not whole or out of range, while a conversion to a float type rounds to the nearest value and fails only if it is too large; when both operands are literals and one is a float, the integer literal becomes a float (`1 + 2.5` is `3.5`); a `while true` loop without `break` has type `Never` | [2](02-types.md#22-primitive-types), [9](09-errors.md) |

The full list of foundational decisions, with the alternatives considered, is in [design foundations](design-foundations.md). The settled questions and their options are in [settled questions](open-questions.md).

## Names considered and rejected

| Name | Reason |
|---|---|
| Selko | Already a company name |
| Kova | Existing Kotlin libraries of that name |
| Seda | SEDA is a well-known server concurrency architecture |
| Rock, Rokk | Sound like the Roc language and AMD ROCm |
| Weft, Brio, Tela | Existing languages |
