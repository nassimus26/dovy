# Design foundations

[Back to the index](../SPEC.md)

These are the decisions that shape everything else. Each is taken here, at design level, with the alternatives that were considered and the reason for the choice. Changing one later means rewriting large parts of the compiler, the runtime or user code, so none of them is left implicit.

Every foundation is **Locked**. Those that were Proposed were settled on their recommended choice on 2026-12-06; see the [decision log](decisions.md).

## 1. Execution

| # | Decision | Choice | Alternatives considered | Why | Status |
|---|---|---|---|---|---|
| F1 | How programs run | Compiled ahead of time to machine code. No bytecode, no virtual machine, no JIT in shipped programs | A virtual machine with bytecode and a JIT; an interpreter; compiling to another platform's bytecode | Instant startup, low memory, one self-contained binary, predictable speed. These are the gains migration must demonstrate | Locked |
| F2 | Runtime | A small library linked into each binary: allocator, reference counting, cycle collector, fiber scheduler, I/O | No runtime at all, as in C and Rust; a full managed runtime | Fibers and automatic memory management need runtime support; keeping it a library keeps binaries small and startup instant | Locked |
| F3 | Targets | Native code for macOS, Linux and Windows on x64 and arm64, and WebAssembly for browsers and server-side runtimes | Native only; WebAssembly through a later port | WebAssembly is where a language runs in the browser, at the edge and as a sandboxed plugin. Designing for it from the start avoids features it cannot express | Locked |
| F4 | Linking | Static by default: one executable containing the program, its dependencies and the runtime. Any dependency can instead be linked dynamically, or loaded lazily on first use, by one line in `dovy.toml` | Dynamic linking by default; a shared runtime installed on the machine | Deployment is copying one file, and whole-program optimization needs to see everything. Dynamic and lazy linking remain available for sharing, splitting and on-demand loading ([chapter 23](23-targets-and-execution.md#239-libraries-dynamic-linking-and-plugins)) | Locked |
| F5 | Compilation unit | The whole program, incrementally. Packages are distributed as source | Separate compilation of binary packages with a stable ABI | Enables specialization of generics, devirtualization and dead-code removal. Incremental caching recovers build speed | Locked |
| F6 | Backends | Three, behind one interface and fed by one MIR: Cranelift for fast dev builds, the REPL and JIT; LLVM for optimized release builds, WebAssembly and embedded targets; MLIR for tensor graphs and GPU kernels (revised 2026-12-08) | LLVM only; Cranelift only; a custom backend | LLVM alone makes edit-run cycles slow; Cranelift alone does not optimize enough, has no GPU or WebAssembly output; neither represents tensor operations, which fusion and tiling need | Locked |
| F7 | Stable binary interface | None for Dovy code in general: Dovy dynamic libraries match only the compiler that built them. Two stable boundaries exist: the C ABI, used by `@Export`, `@Layout(C)` and every binding, and versioned plugin interfaces with a fixed layout for boundary types | A stable Dovy ABI for everything, as Swift has | A general stable ABI freezes layout and calling conventions and blocks optimizations. Plugin interfaces give stability exactly where it is needed. A general one can be added later; it cannot be removed | Locked |

## 2. Memory

| # | Decision | Choice | Alternatives considered | Why | Status |
|---|---|---|---|---|---|
| F8 | Memory management | Automatic, by compile-time-optimized reference counting, with a per-fiber backup collector for cycles | A tracing garbage collector (Go, C#); ownership and borrowing checked by the compiler (Rust); manual (C) | No pauses and prompt release, without asking every developer to satisfy a borrow checker. A tracing collector costs memory headroom and pauses; ownership costs learnability and makes automatic migration of garbage-collected code impractical | Locked |
| F9 | Data layout | Value types stored inline, guaranteed; classes on the heap | Everything a heap object; layout left to the optimizer | Flat data is where most of the memory and cache gain over virtual-machine languages comes from. A guarantee lets developers rely on it | Locked |
| F10 | Two kinds of type | `value` (no identity, copied) and `class` (identity, shared). The developer chooses; there is no default | Values only; classes only; a default kind | Some things need identity, some are plain data. Migration needs both | Locked |
| F11 | Value mutation | Mutable value semantics: a mutation affects only the copy it is made on | Immutable values rebuilt on change | `p.x = 3` is what people write; aliasing bugs are impossible by construction | Locked |
| F12 | Memory safety | Safe by default: no use after free, no null dereference, no out-of-bounds access, no data races. `unsafe` blocks opt out locally | Unsafe by default (C, C++); no escape hatch | Safety without a way out makes bindings and the lowest library layers impossible to write in the language | Locked |

## 3. Type system

| # | Decision | Choice | Alternatives considered | Why | Status |
|---|---|---|---|---|---|
| F13 | Typing discipline | Static and nominal, with local inference | Dynamic typing; structural (Go interfaces, TypeScript) | Errors at build time, fast code, and tools that understand the program. Nominal types make intent explicit | Locked |
| F14 | Dynamic typing | A `dyn` type, opt-in, for migrated code and interop | None; dynamic by default | Dynamically typed languages cannot be migrated automatically without it. Keeping it opt-in keeps new code fast and checked | Locked |
| F15 | Null | Types are non-null by default; `T?` is explicit and checked | Null in every reference type (C#, Go); an `Option` type without syntax support | Removes the most common runtime failure with the least syntax | Locked |
| F16 | Generics | Reified and specialized per type. No erasure | Type erasure; boxed generics (Go before 1.18) | `List<Point>` must be flat and calls direct. Types are available to compile-time reflection | Locked |
| F17 | Abstraction | One abstract construct, `trait`, covering interfaces and abstract classes, with optional state | Separate `interface` and `abstract class` (C#, PHP); type classes without state (Rust, Haskell) | One concept instead of two that differ only by fields | Locked |
| F18 | Inheritance | Many traits, one line of inherited state, classes closed unless `open`. Delegation built in | Multiple inheritance of state (C++); no inheritance (Rust, Go) | Covers what object-oriented programs do, without the diamond problem, and keeps field access fast | Locked |
| F19 | Dispatch | Static by default; dynamic only through a trait used as a type, always written `any Trait`, or an `open` member | Virtual by default | Direct calls inline. Whole-program knowledge removes most remaining dynamic calls | Locked |
| F20 | Paradigm | Object-oriented and functional together: classes, traits and methods; values, enums, pattern matching, lambdas and immutable bindings | One paradigm only | It is what Kotlin, Swift, Scala and Rust developers already combine | Locked |
| F21 | Operator overloading | Allowed, through a fixed set of operator traits. No new symbols | None (Go); free-form operators (Scala, Haskell) | Mathematics, money and tensors need it; a fixed set prevents unreadable code | Locked |
| F22 | Arithmetic | Checked: overflow, division by zero and lossy conversion fail. No implicit numeric conversion | Wrapping (Go, C#); undefined behaviour (C); checks only in dev builds (Rust) | Silent wrong numbers are worse than a failure. The same behaviour in dev and release | Locked |
| F23 | Evaluation | Strict and left to right. Laziness is explicit (`Seq`, `lazy let`) | Lazy by default (Haskell) | Predictable cost and order of effects | Locked |

## 4. Errors and control

| # | Decision | Choice | Alternatives considered | Why | Status |
|---|---|---|---|---|---|
| F24 | Recoverable errors | Values: `Result<T, E>` with postfix `?` | Exceptions (C#, C++); error codes (Go, C) | Failure is visible in signatures and cannot be forgotten, at the cost of one character per call | Locked |
| F25 | Bugs | `fail` unwinds the fiber and fails its task; isolated at boundaries with `catchFailure` | Abort the process; exceptions for everything | A bug in one request must not take the service down, and must not be handled as ordinary control flow | Locked |
| F26 | Resource cleanup | Deterministic: reference counting plus `use` | Finalizers run by a collector; `defer` | Files, locks and connections are released at a known point | Locked |

## 5. Concurrency

| # | Decision | Choice | Alternatives considered | Why | Status |
|---|---|---|---|---|---|
| F27 | Unit of concurrency | Fibers scheduled over OS threads, with no function colouring. Platform threads are available when needed | OS threads only; `async` functions and futures (Rust, C#, JavaScript); actors only (Erlang) | Blocking code stays simple and scales to millions of tasks. No split of the ecosystem into synchronous and asynchronous halves | Locked |
| F28 | Structure | Structured concurrency: tasks are owned by a scope and cannot outlive it | Free-floating tasks and threads | No leaked tasks, reliable cancellation, errors that reach someone | Locked |
| F29 | Shared state | Shared memory with checked sharing: data is confined to a fiber unless it is a value or a `shared class`. Locks, atomics and channels are all provided | Unchecked shared memory (Go, C++); message passing only (Erlang); ownership (Rust) | Keeps the familiar model and its tools while making "forgot to synchronize" a compile error | Locked |

## 6. Code organization and evolution

| # | Decision | Choice | Alternatives considered | Why | Status |
|---|---|---|---|---|---|
| F30 | Metaprogramming | Compile-time evaluation, compile-time reflection and annotations. Runtime reflection only for types that opt in with `@Derive(Reflect)`, from tables generated at build time; no syntax macros | Runtime reflection; macros (Rust, Lisp) | Checked at build time, free at run time, and readable. Runtime reflection is what makes ahead-of-time compilation of reflection-based frameworks hard | Locked |
| F31 | Modules | A directory is a package; everything is private (to its type, or its file) by default, `internal` opens it to the package and `pub` exports it; the packages of one project may import each other, and libraries may not depend on each other in a cycle ([12.2](12-modules-and-packages.md#122-imports)) | Package-level by default; public by default | Exposure is always a written decision, every unmarked declaration has its users in one place, and library APIs are explicit | Locked |
| F32 | Language evolution | Editions: each package declares the language version it is written in, and editions interoperate | Never break anything; break freely | Mistakes can be corrected without stranding existing code | Locked |
| F33 | Standard library | Batteries included for services: HTTP, JSON, SQL, logging, testing, concurrency | A minimal core with everything else third-party | A new language has no ecosystem; migrated services must run on day one | Locked |
| F34 | Tooling | One official tool: build, test, format, lint, document, debug, migrate | Separate tools chosen by each project | No setup, no style debates, one way to do each thing | Locked |
| F35 | Syntax family | Braces, expression-oriented, no semicolons, words for logic (`and`, `or`, `not`), symbols only for frequent operations | Significant indentation; C-style with semicolons | Familiar to Kotlin, Rust, Swift and C# developers; migration output reads naturally | Locked |
| F36 | Text | Strings are immutable UTF-8 | UTF-16 (JavaScript, C#); byte strings | Compact, and the encoding of files, networks and every other modern language | Locked |

## 7. Interoperability and adoption

| # | Decision | Choice | Alternatives considered | Why | Status |
|---|---|---|---|---|---|
| F37 | Foreign code | The C ABI is the hub. Interpreted languages are embedded in-process; compiled and managed languages reach Dovy through generated bridges. The languages covered are listed in [chapter 15](15-interop.md) | Run on another language's virtual machine or interpreter to reuse its libraries directly | Running on a host VM would give up F1. Bridges keep libraries reachable while the native ecosystem grows | Locked |
| F38 | Adoption path | Automatic, test-verified migration from existing languages (listed in [chapter 16](16-migration.md)), with compatibility libraries that preserve behaviour and are refined away over time | Manual porting; source-compatible dialects | Nobody rewrites a working system by hand for a new language. Proof by the project's own tests is what makes the result trustworthy | Locked |
| F39 | AI workloads | Native and first class in 1.0: portable `Simd`, `Tensor` on CPU and GPU with fusion, `@Kernel` for CUDA, ROCm, Metal, Vulkan and WebGPU, `@Differentiable`, and direct bindings to vendor GPU and ML libraries; existing frameworks stay usable through interop | Interop with existing frameworks only, and a native stack after 1.0 | AI is a lead domain and Dovy must be the fastest practical choice for it. A language that has to call into another runtime to train or run a model cannot beat that runtime; one that compiles the model, its kernels and its gradients together, and calls vendor libraries directly, can | Locked |

## 8. Project

| # | Decision | Choice | Alternatives considered | Why | Status |
|---|---|---|---|---|---|
| F40 | Implementation language | Rust | C++; OCaml; self-hosting from the start | The best compiler-building libraries (Cranelift, LLVM bindings, incremental query engines), memory safety, and the owner's experience | Locked |
| F41 | Licence | Code under a dual licence: MIT or Apache-2.0, at the user's choice, with their standard notice requirements, the migration tool included. Specification and documentation under CC BY-NC-SA 4.0, with a commercial licence (10% royalty) for paid books, courses, trainings and certifications that reproduce them | Apache-2.0 alone; MIT alone; copyleft; source-available | MIT is the simplest for adopters; Apache-2.0 adds a patent grant that companies' lawyers ask for; offering both removes every objection. Keeping the standard notice requirements preserves attribution to Dovy and its author | Locked |
| F42 | Performance as a release gate | Normative per-domain targets for AI, mathematics and web against the fastest C, C++ and Rust code and against managed stacks; a benchmark suite on dedicated machines on every merge; a release is blocked by a missed target or a regression over 2% ([chapter 27](27-performance.md)) | Targets as aspirations; benchmarks published occasionally | Speed is half of Dovy's reason to exist. Targets that nothing enforces erode release by release; gates make every regression a bug that is fixed before it ships | Locked |

## What follows from these

Several properties are consequences, not separate choices:

- **No "write once, run anywhere" binary** (from F1). Cross-compilation and WebAssembly replace it.
- **No runtime class loading, and no implicit reflection** (from F1, F30). Plugins are dynamic libraries or WebAssembly components; a type is inspectable at run time only if it derives `Reflect`.
- **Frameworks built on reflection cannot be migrated line by line** (from F30). They are mapped to compile-time equivalents.
- **Binary packages are not distributed** (from F5, F7). Packages are source.
- **Peak throughput on long-running, highly dynamic code may trail a warmed-up JIT** (from F1). Profile-guided optimization narrows the gap; the benchmarks must report it.
- **Reference-counting cost is paid on shared objects** (from F8). Values and fiber-confined objects keep it low.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
