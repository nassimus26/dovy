# The Dovy language specification

Version 0.4, 2026-12-08

Dovy is a statically typed, compiled, general-purpose language. It aims to be as readable as Kotlin or Swift, to be the fastest practical language for AI, mathematics and web services with predictable memory use, to build fast, and to take existing Java, Python, PHP and Rust projects with it through automatic, verified migration.

This file is the entry point. The specification is split into chapters under [`spec/`](spec/).

The specification is licensed under [CC BY-NC-ND 4.0](LICENSE-DOCS); commercial use needs a [commercial licence](COMMERCIAL-LICENSE.md). The compiler and tools are under MIT or Apache 2.0 ([26.7](spec/26-evolution.md#267-licence)).

## How to read it

Every decision in this specification is **Locked**: decided by the project owner, and changed only by an explicit new decision recorded in the [decision log](spec/decisions.md). Draft 0.3 settled every point that was still Proposed or Open on its recommended option, and draft 0.4 did the same for the questions two reviews of the text raised, so no question is open. The options that were weighed are kept in [design foundations](spec/design-foundations.md) and [settled questions](spec/decisions.md#settled-questions).

The compiler on `main` implements most of the language; the [implementation status](spec/roadmap.md#implementation-status) lists what is still being built.

## Chapters

### Start here

| Document | Covers |
|---|---|
| [Design foundations](spec/design-foundations.md) | The 42 decisions that shape everything else, each with its alternatives and reasons: no virtual machine, memory management, type system, concurrency, targets |
| [A tour of Dovy](spec/00-tour.md) | The language in fifteen minutes |

### The language

| # | Chapter | Covers |
|---|---|---|
| 1 | [Lexical structure](spec/01-lexical.md) | Source text, comments, identifiers, keywords, literals, statement termination |
| 2 | [Types](spec/02-types.md) | Primitives, strings, values, classes, enums, tuples, nullable types, generics, traits, `any` and `some`, `dyn`, inference |
| 3 | [Bindings and functions](spec/03-bindings-and-functions.md) | `let`, `var`, `const`, parameters, named and default arguments, lambdas, closures, extensions, `main` |
| 4 | [Type members](spec/04-type-members.md) | Fields, construction, methods, properties, static members, nested types, `extend`, operators |
| 5 | [Traits and inheritance](spec/05-traits-and-inheritance.md) | Traits as interfaces and abstract classes, state, delegation, class inheritance, closed hierarchies |
| 6 | [Visibility](spec/06-visibility.md) | Private by default, `internal`, `protected`, `pub`, `pub(read)`, re-exports |
| 7 | [Expressions and operators](spec/07-expressions.md) | Precedence, arithmetic, comparison, null operators, ranges, indexing, assignment |
| 8 | [Control flow and pattern matching](spec/08-control-flow.md) | `if`, `match`, patterns, loops, labels, `use`, sequences |
| 9 | [Null, errors and cleanup](spec/09-errors.md) | `T?`, `Result`, postfix `?`, error types, `fail`, `use` |
| 10 | [Memory model](spec/10-memory.md) | Layout, reference counting, cycles, safety guarantees, `unsafe` |
| 11 | [Concurrency](spec/11-concurrency.md) | Fibers, `async`/`await`, structured concurrency, `shared class`, channels |
| 12 | [Modules, packages and projects](spec/12-modules-and-packages.md) | Packages, imports, `dovy.toml`, dependencies from GitHub and Git tags, lock file, vendoring, C, C++, Python, Java, Rust, Go and npm dependencies from their own ecosystems, features, editions, profiles |
| 13 | [Annotations and compile-time code](spec/13-annotations-and-comptime.md) | Annotations, `const`, compile-time reflection, `@Derive` |
| 14 | [Numerics, mathematics and AI](spec/14-numerics-and-ai.md) | Operator overloading, slicing, numeric types, SIMD, NumPy and PyTorch, tensors, GPU kernels, automatic differentiation |
| 29 | [Distributed execution](spec/29-distributed-execution.md) | One program over many machines: nodes and clusters, remote tasks, objects and channels, what may cross machines, failure as `Result`, supervision, rolling upgrades, consensus, distributed pipelines and training, simulated clusters in tests |
| 30 | [User interfaces: Dovy-UI](spec/30-user-interfaces.md) | The `ui` package: one declarative toolkit drawing the same interface on macOS, Windows, Linux, iOS, Android and the web; reactive state, responsive layouts by size class and container, focus that follows the source order, direct handles to components, its own GPU renderer, accessibility everywhere, WebAssembly with a semantic DOM layer on the web, live reload, previews and UI tests |
| 31 | [Scripts in a running program](spec/31-scripting.md) | Dovy source loaded by a running program without a rebuild: the host API (`@ScriptApi`), loading and calling with typed signatures, a sandbox of capabilities and limits (time, memory, tasks, depth), hot reload, tools for script writers, scripts built ahead of time as WebAssembly components |
| 32 | [Facts about values](spec/32-facts.md) | What the compiler knows about a value at a point: types with a condition (`where`), facts inferred from `if`, `match`, loops, `require` and `assert`, `requires` and `ensures`, what is proved and what is checked at run time, the listing of both, proofs that remove bounds and conversion checks |
| 33 | [Costs, finished objects, recorded runs and compatibility](spec/33-costs-states-compatibility.md) | A design, not built: `dovy check --costs` and `@NoCopy`, `@Live` methods that are not called on a closed or consumed object, the `check-then-act` lint made exact, `dovy run --record` and `dovy replay`, `dovy check --compatibility` over conditions, contracts and summaries |
| 34 | [Effects in function types](spec/34-effects.md) | `@NoSuspend`, `@NoAlloc` and `@NoFail` as three cases of one rule: inferred, written only to restrict, on functions, on trait and `open` methods and before a function type; `dovy check --effects` |

### The ecosystem

| # | Chapter | Covers |
|---|---|---|
| 15 | [Interoperability](spec/15-interop.md) | C, Python, Rust, Go, Java, C++, WebAssembly; one-step dependencies; native Dovy libraries first |
| 16 | [Migration](spec/16-migration.md) | `dovy migrate`: model translation and its verification, analyses, compatibility libraries, mappings, porting kit, report |
| 17 | [Standard library](spec/17-standard-library.md) | Modules, collections, strings, web, SQL, time, logging |
| 18 | [Tooling](spec/18-tooling.md) | The `dovy` command, diagnostics, formatter, lints, editor support, documentation |
| 19 | [Testing](spec/19-testing.md) | `test`, `assert`, mocks, property tests, benchmarks, coverage |
| 20 | [Debugging and observability](spec/20-debugging.md) | Debugger, fibers, stack traces, runtime inspection, profiling and the flight recorder |
| 24 | [Built-in conveniences](spec/24-conveniences.md) | Validation, serialization, configuration, dependency injection, HTTP controllers and clients, checked SQL, caching, scheduling, resilience, events, mapping between types |
| 28 | [Collections and streams](spec/28-collections-and-streams.md) | Collection types and their costs, copy-on-write, persistent and thread-safe collections, fused pipelines, lazy, concurrent, push-based, parallel and I/O streams |

### The implementation and the project

| # | Chapter | Covers |
|---|---|---|
| 21 | [Implementation architecture](spec/21-implementation.md) | Compiler pipeline, crates, representation, runtime, the three backends (Cranelift, LLVM, MLIR) and their shared interface |
| 22 | [Grammar](spec/22-grammar.md) | EBNF summary and disambiguation rules |
| 23 | [Targets and execution model](spec/23-targets-and-execution.md) | Ahead-of-time native code with no virtual machine, native platforms, cross-compilation, WebAssembly |
| 25 | [Semantic rules and conformance](spec/25-semantics.md) | Name resolution, subtyping, inference, evaluation and initialization order, concurrent memory model, undefined behaviour in `unsafe`, C layout, floating point, the conformance suite |
| 26 | [Versions, evolution and governance](spec/26-evolution.md) | Release cadence, stability guarantee, deprecation, design proposals, security process, licence |
| 27 | [Performance goals and benchmark gates](spec/27-performance.md) | Normative targets for AI, mathematics and web, the release backend, SIMD, tensors, GPU, automatic differentiation, zero-copy I/O, benchmark gates on every release |
| | [Roadmap](spec/roadmap.md) | Phases, effort estimates, deliverables, risks |
| | [Decision log](spec/decisions.md) | What was decided, and when, and the settled questions with the options that were weighed |

## Goals

In priority order:

1. **Readable and concise.** Code should say what it does with the fewest tokens that stay obvious to a reader six months later.
2. **The fastest practical choice for AI, mathematics and the web.** Compiled ahead of time to machine code, with no virtual machine and no bytecode. No JIT warm-up, no tracing garbage collector pauses, flat data layout. Portable SIMD, tensors, GPU kernels and automatic differentiation are native, and vendor GPU and ML libraries run at full speed. This goal is normative: if Dovy is not faster than the established languages of these domains, it has failed, and a missed target blocks a release ([chapter 27](spec/27-performance.md)).
3. **Runs everywhere that matters.** Native binaries for macOS, Linux and Windows, and WebAssembly for browsers and edge platforms, cross-compiled from any machine.
4. **Fast builds.** A dev build after a one-function change should take under a second on a 100k-line project.
5. **Debuggable from day one.** Breakpoints, stepping, value inspection and fiber-aware stack traces are part of the first release.
6. **Automatic, verified migration** from Java, then Python, then PHP and Rust.
7. **Easy bindings** to C, Python, Rust, Java and C++ libraries.
8. **General purpose**, object-oriented and functional, with web services, mathematics and AI as the lead domains.

### Performance targets

These targets are normative and are checked by the benchmark gates of [chapter 27](spec/27-performance.md) on every release. What has been measured so far is in [27.9](spec/27-performance.md#279-benchmark-gates). "Reference" means the fastest widely used C, C++ or Rust implementation; "managed stacks" means the most used virtual-machine and interpreted languages of the domain in their best production configuration.

| Metric | Target |
|---|---|
| Release-build scalar code | Within 1.1x of reference (geometric mean); no benchmark worse than 1.5x |
| Numeric loops, SIMD, auto-vectorized loops | Parity with reference (within 1.05x) |
| CPU tensor operations | At least 95% of the fastest BLAS-based library; fused element-wise chains at least 2x faster than eager libraries |
| GPU matrix products, convolutions, attention | At least 95% of the vendor libraries; `@Kernel` code within 1.15x of hand-written CUDA or Metal |
| Training and inference | Step time at least equal to the leading frameworks; lower inference latency than their eager mode |
| Web throughput | Within 10% of the fastest C, C++ or Rust frameworks; at least 3x managed stacks |
| Web p99 latency | At most a third of managed stacks |
| Memory against managed stacks | 2x to 5x lower |
| Startup of a web service | Under 10 ms |
| Dev-build incremental rebuild | Under 1 s |

Reference counting, bounds checks and overflow checks would cost speed if they ran in hot loops; [chapter 27](spec/27-performance.md#274-checks-that-cost-nothing-in-hot-loops) requires the compiler to remove them there and to report any that remain.

## Design rules

### The test every feature passes: power without unnecessary complexity

Dovy is judged on what a program in it says and guarantees, not on how many features it has. A feature enters the language, the standard library or a tool only if it passes all seven principles below, and it is judged against them again whenever it changes. Each principle is stated with what it rules out. *(Locked, 2026-12-27)*

| # | Principle | The feature must | Ruled out |
|---|---|---|---|
| 1 | **Readability** | Be understood where it is used, by a reader who has not seen its declaration | Syntax a library can redefine: macros that rewrite syntax, user-defined operator symbols, an argument that a callee can evaluate more than once |
| 2 | **Writability** | Ask the author only for what the compiler cannot find out | Annotations that restate what the code shows: lifetime annotations, proof scripts, a wrapper type written only to pass a check, a signature repeated in an implementation |
| 3 | **Understandability** | Behave in a way that is predictable from the code around it | Behaviour decided out of sight: laziness by default, implicit conversions, inference that makes what a function does depend on another function's body, a program that compiles or not by a solver's heuristics or time limit, a feature that a program has to know about without using it |
| 4 | **Safety** | Fail at compile time, or at a stated point at run time with a message, never silently | Undefined behaviour outside `unsafe`, a claim the compiler accepts without proving or checking it, a check that can be switched off for speed |
| 5 | **Performance** | Cost nothing where it is not used, and have a cost that can be seen and removed where it is | A run-time price paid by every program, a check the compiler neither removes nor reports, an abstraction that allocates behind a plain-looking expression |
| 6 | **Consistency** | Reuse the rules a developer already knows, so that learning one feature helps with the others | A second mechanism with the same meaning as one the language has, a feature with its own rules for scope, flow or naming where existing ones apply |
| 7 | **Verifiability** | Make a promise that the compiler, a test or a report can check | A contract kept in a comment, an annotation nothing enforces, a guarantee nobody can list |

- **One rule governs the seven: every increase in the complexity of the language must remove more complexity from the programs written in it.** A compiler may be sophisticated; a developer must not need to understand that sophistication to write ordinary code. *(Locked, 2026-12-27)*
- A feature that gains on one principle by losing on another is accepted only with an entry in the [decision log](spec/decisions.md) that says what was traded and why. Safety is not traded: a promise that a build cannot substantiate is a run-time check, an error or a stated limit, never an assumption.
- Four things are refused on these grounds and are not reconsidered without a new decision: lifetime annotations (2), macros that rewrite syntax (1), laziness by default (3), and a second mechanism with the same meaning as one the language has (6).
- Power comes from few features that combine. [Facts about values](spec/32-facts.md) are the example: null checks, type tests, validation constraints, contracts, bounds checks and conversions follow one set of rules.

### The rules

- **One concept per problem.** A feature that duplicates an existing one is rejected, however good it is elsewhere. This is why interfaces and abstract classes are one construct, why there are no exceptions next to `Result`, and why there is one formatter with no options. *(Locked)*
- **Symbol rule.** An operation gets a symbol only if it is very frequent and has one obvious meaning. Everything else is a word or a method. *(Locked)*
- **The safe form is the short form.** Unsafe, slow or surprising constructs are the ones that need extra syntax.
- **A complete language.** The specification covers everything a modern language is expected to have. A missing area is a defect in the specification.
- **Foundations are decided, not assumed.** Every choice that shapes the whole design is stated in [design foundations](spec/design-foundations.md) with its alternatives and its reason.

## Where each idea comes from

| Area | Borrowed from | Dovy |
|---|---|---|
| Value types, flat layout | C#, Swift | `value`, guaranteed inline, mutable value semantics |
| Concurrency | Go, Kotlin | Fibers, structured concurrency, no function colouring |
| Null safety | Kotlin, Swift | `T?`, `?.`, `??`, narrowing |
| Errors | Rust, Swift | `Result`, postfix `?`, no exceptions |
| Data modelling | Rust, Kotlin, ML | Enums with data, exhaustive `match`, patterns |
| Memory | Swift, Koka, Lean 4 | Optimized reference counting, no tracing collector |
| Abstraction | Rust traits, Scala traits, Kotlin | `trait` with optional state, delegation, extensions |
| Compile-time code | Zig, C# | Compile-time reflection and annotations; runtime reflection only for types that opt in |
| Gradual typing | TypeScript | `dyn`, for migrated and interop code |
| Numerics | Julia, Fortran | Operator traits, `@`, `**`, multi-dimensional slicing |
| Tooling | Go, Cargo | One `dovy` command, one static binary |
| Ergonomics | Kotlin, Swift | Interpolation, named and default arguments, lambdas with `it` |
| Fault tolerance | Erlang | Supervisors, as a library |
| Distribution | Erlang, Orleans, Ray, Spark, FoundationDB | Remote tasks, objects and channels with checked transfer, failure in the type, structured concurrency across machines, deterministic cluster simulation |
| Accelerators and gradients | Julia, Swift, CUDA | Portable `Simd`, `@Kernel` for every GPU vendor, `@Differentiable` as a compiler transform |

## Out of scope for 1.0

- Tensor shapes in types ([14.8](spec/14-numerics-and-ai.md#148-shapes-in-types-research)). Shapes are checked at run time, and at compile time where they are constants.
- Full C++ interop. A practical subset comes in 1.0 (Phase 8).
- Implicit runtime reflection. Compile-time reflection replaces it, and a type is inspectable at run time only when it opts in with `@Derive(Reflect)` ([13.5](spec/13-annotations-and-comptime.md#135-reflection)).
- User-defined operator symbols and syntax macros.

<p align="center">
  <img alt="Dovy app icon" src="assets/logo/dovy-app-icon-gradient-512.png" width="128">
</p>

---

This document is licensed under [CC BY-NC-ND 4.0](LICENSE-DOCS), like the documentation.
