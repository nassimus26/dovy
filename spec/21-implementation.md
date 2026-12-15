# 21. Implementation architecture

[Back to the index](../SPEC.md)

The compiler is written in Rust today and is rewritten in Dovy in Phase 4 of the [roadmap](roadmap.md), keeping the architecture of this chapter: the Dovy-written compiler is in `compiler/`, is built by the Rust one until it builds itself, and each of its stages must give the output of the same stage of the Rust compiler (the `selfhost` test compares their syntax trees). It is built with three code generators fed by one MIR: Cranelift for dev builds, the REPL and the JIT of hot reload; LLVM for release builds, WebAssembly and every other target Cranelift lacks; and MLIR for tensor graphs and GPU kernels. *(Locked)* The rest is **Locked** as well. Why three, and what each must do, is in [21.8](#218-three-backends-one-behaviour).

## 21.1 Pipeline

```
source ─► lexer ─► parser ─► syntax tree ─► name resolution ─► type check ─► HIR
                                                                             │
                 ┌───────────────────────────────────────────────────────────┘
                 ▼
           compile-time evaluation (constants, annotations, reflection)
                 │
                 ▼
           MIR: explicit control flow and ownership
             · match compilation        · reference-count insertion and removal
             · value layout             · generic specialization
             · closure conversion       · devirtualization, inlining (release)
                 │
         ┌───────┴──────────┬─────────────────────────┐
         ▼                  ▼                         ▼
     Cranelift            LLVM                      MLIR
     (dev, REPL, JIT)     (release, WebAssembly,    (tensor graphs, @Kernel:
         │                 tier 3, embedded)         linalg ─► vector ─► LLVM IR for CPU;
         │                  │                        gpu ─► PTX, AMDGPU, SPIR-V ─► MSL, WGSL)
         └─────────┬────────┴─────────────────────────┘
                   ▼
     object files + embedded kernels + debug info ─► linker ─► one static binary (program + runtime)
```

## 21.2 Crates

| Crate | Responsibility | Main dependency |
|---|---|---|
| `dovy_syntax` | Lexer, hand-written parser with error recovery, lossless syntax tree | `logos`, `rowan` |
| `dovy_hir` | Name resolution, type inference and checking, trait resolution, exhaustiveness, shareability | `salsa` |
| `dovy_comptime` | Interpreter for compile-time code | |
| `dovy_mir` | Ownership IR and its passes | |
| `dovy_codegen_cranelift` | Dev backend and REPL JIT | `cranelift` |
| `dovy_codegen_llvm` | Release backend; WebAssembly, tier-3 and embedded targets | `inkwell` |
| `dovy_codegen_mlir` | Tensor graphs and `@Kernel` functions: the `dovy.tensor` and `dovy.kernel` dialects, fusion, tiling, GPU code | `melior` (MLIR's C API) |
| `dovy_codegen` | The backend interface all three implement, and the reference MIR interpreter | |
| `dovy_runtime` | Allocator, counts, cycle collector, fibers, scheduler, I/O | |
| `dovy_std` | Standard library, mostly written in Dovy | |
| `dovy_pkg` | Manifest, version resolution, Git fetching, the package cache and lock file | `gix` |
| `dovy_cli` | The `dovy` command, build graph, cache | |
| `dovy_fuzz` | Coverage-guided fuzz targets for the front end and the MIR verifier | `cargo-fuzz` |
| `dovy_lsp`, `dovy_dap`, `dovy_fmt`, `dovy_doc` | Editor and documentation tools | `tower-lsp` |
| `dovy_ffi_c`, `dovy_ffi_py`, `dovy_ffi_rust`, `dovy_ffi_java` | Binding generators and bridges | `libclang` |
| `dovy_migrate_java`, `dovy_migrate_py`, `dovy_migrate_php`, `dovy_verify` | Migrators and the verification harness | |

The table is the layout at 1.0. A crate is split out when its part is built, not before. Status: `dovy_syntax`, `dovy_hir`, `dovy_mir`, `dovy_codegen`, `dovy_codegen_cranelift`, `dovy_codegen_llvm`, `dovy_runtime`, `dovy_pkg`, `dovy_cli` and `dovy_fuzz` exist, and the reference MIR interpreter is its own crate, `dovy_interp`, until it joins `dovy_codegen`. Until their crates exist, the compile-time interpreter lives in `dovy_hir`, the formatter, the debug adapter and C imports in `dovy_cli`, and the standard library's first part is the prelude in `dovy_hir`.

## 21.3 Front end

- **Incremental from the first commit.** Each fact (the signature of a function, the layout of a type, the body's type-check result) is a cached query, recomputed only when its inputs change. A change inside a function body re-checks that function alone.
- **One front end for the compiler and the editor.** The language server runs the same queries, so the two cannot disagree.
- **Error-tolerant parsing.** The parser always produces a tree, so the editor works on incomplete code.
- **Type checking** is bidirectional and local to a function body. Parameter types and the return types of `pub` functions are written; an inferred return type is its own cached query, so once it is known, functions are checked independently and in parallel.

### The dependency graph

Incremental compilation is correct only if every query lists everything it reads. The queries and their inputs are fixed here, so the graph can be checked:

| Query | Reads | Recomputed when |
|---|---|---|
| `parse(file)` | The file's text | The text changes |
| `items(file)` | `parse(file)` | An item is added, removed or renamed, or a header changes |
| `signature(item)` | The item's header; `resolve` of the names in it | The header changes, or a name in it resolves differently |
| `resolve(scope, name)` | `items` of the files in scope; imports | An item of that name appears or disappears in scope |
| `inferredReturn(fn)` | `check(fn)` | Only for non-`pub` expression-bodied functions ([2.17](02-types.md#217-type-inference)) |
| `check(fn)` | The body; `signature` and `inferredReturn` of what it calls; `layout` of what it builds | Any of those changes |
| `effects(fn)` | `check(fn)`; `effects` of its callees | Whether it may park, for 11.6, changes |
| `lockOrder(program)` | `effects` and the calls made under each object lock | An edge appears or disappears |
| `layout(type)` | The type's fields; `layout` of their types | A field changes |
| `mir(instance)` | `check(fn)`; `layout` of the type arguments | Either changes |
| `object(instance)` | `mir(instance)`; target and build profile | Either changes |

- **Early cut-off.** A query whose result is unchanged after recomputation does not invalidate what reads it. Editing a body that keeps its signature, its inferred return type and its effects re-checks and recompiles that function alone.
- **Whole-program facts are queries too.** `lockOrder` and devirtualization read only the summaries they need (edges and implementation lists), so a body edit that keeps them does not re-run them.
- **Checked dependencies.** In the compiler's debug builds, each query records what it read, and a test rebuilds every project of the conformance suite from scratch after random edits and compares the result with the incremental build, byte for byte.
- **Status:** implemented for the front end in `dovy_hir::incremental` and `dovy_hir::effects`. `parse(file)` is cached by the file's text; `items` is one fingerprint of every token outside bodies, so a header change re-checks every body; `check(fn)` records the inferred result and field types it read and is reused when they hold; `effects(fn)` is reused with its body; `lockOrder(program)` is reused when every body's facts are unchanged, and so is the walk of each unchanged body, moved with it. Lock-order cycles are found again each time, from the edges. A debug test edits the conformance programs at random and compares every incremental result, diagnostics included, with a check from scratch. `object(instance)` is implemented for dev builds in `dovy_codegen_cranelift::cache`: each function's machine code is kept on disk under the build directory, keyed by Cranelift's hash of the function's IR and the target, so a function is reused exactly when compiling it again would give the same code, with no dependency tracked by hand. Moving code to other lines reuses it, and stack traces still give the current lines, since lines are kept beside the code and not in it. The cache is kept under 512 MB, least recently used first; `DOVY_CACHE=0` turns it off. `signature(item)` is implemented for free functions: when only the types in such functions' headers changed (every other item, and the shape of each type, unchanged), every body is kept except those whose text names a changed function, which are checked again. A body is reused only if every declaration keeps its id; the check confirms it afterwards and checks from scratch when one did not. Headers that generate declarations (`main`, `some` types) count as items. A random-edit run of the conformance programs that edits header types as well found four older bugs, now fixed: a line break removed between declarations, the generated members of `@Builder` types, default values read against their function's header, and traits used as types inside reused bodies. Members of classes, value types, enums and traits count as such items too, except those the language calls without naming them (`compare`, `get`, `set`, `iterator`, `next`, `hasNext`, `contains`, `show`, `hash`, `equals`, `close`, `invoke`, `builder`, `default`, `fromRaw`, `parse`, `count`, and generated `__` members), whose callers' text need not mention them; a constructor counts as naming every member, since its text is the whole type. Fields of classes and value types count too: a field's readers are the bodies that name it or its type, since constructor calls and patterns may take fields by position; a type with an annotation (`@Builder`, `@Data`, `@Derive`) keeps its fields whole-program items, since the members it generates read their types unnamed. `resolve(item)` is implemented for free functions: adding, removing or renaming a free function (every other item, and the headers of the functions that stay, unchanged) keeps every body except those whose text names an added or removed function, which are checked again, since a call there may now resolve elsewhere or not at all. Ids of declarations shift when one is added, so a kept body has its calls moved to the new ids, matched by name and occurrence; a body whose call cannot be matched is checked again. Bodies with diagnostics are not kept on this path, since a "did you mean" suggestion reads every name in scope. Generic and annotated free functions stay whole-program items. A body's dependencies include every part of its own name, so a member's default value is checked again when its member's header changes. `layout(item)` is implemented for the fields of classes and value types that are neither annotated nor `open`: adding, removing or reordering such fields (every other item unchanged) keeps every body except those whose text names the type or any of its fields, old or new, since a kept body reads fields by position and the others move. Fields of `open` classes stay whole-program items, since subclasses' constructors read their types and subclasses' fields come after them, under the subclasses' names. A random-edit run that adds fields at the start of headers found two older bugs, now fixed: an unterminated string as an enum's backing value made the generated `raw` fail to parse, and a body edit that made a generic function reflective left its callers' cached calls in place of expansions; callers now read whether each generic function they call is reflective. `mir(instance)` is due: on 15 December lowering measured 11% of a cold build of the compiler written in Dovy and 23% of a rebuild after a one-line change (1.2 s over 13,766 functions), and the query is on the roadmap's Phase 7. `dovy build --timings` (and `dovy run --timings`) prints how long each phase took and its share: loading, checking, lowering to MIR, code generation and linking. Measured with it on the conformance programs, with the compiler built optimized: checking takes about 6 ms, lowering about 1 ms (2%), code generation 20 ms cold and 10 to 12 ms with the object cache warm, and linking 21 to 29 ms, which is mostly the system linker's own start-up (a one-line C program links in 13 to 26 ms here). So `mir(instance)` waits: lowering stays whole-program until it shows in these numbers, and the next gain for dev builds is linking, in process, with the bundled linker that cross-compilation brings ([23.4](23-targets-and-execution.md#234-cross-compilation)). Above all of it, `build(program)` has a whole-build fingerprint: a digest of everything the executable is made from, the `dovy` executable itself (whose standard library is embedded), the options and target, every `DOVY_*` environment variable, the text of every source file of the unit (dependencies, standard packages and generated bindings included), every file `embed` and `embedBytes` read, the C side (the headers each `import c` binding was made from, as its stamp lists them, the objects of inline C shims, and each library, archive and include directory given to clang and the linker) and the manifest and lock file. When the executable is there, unchanged in size and time since it was built, and was built from the same fingerprint, `dovy build` and `dovy run` skip checking, lowering, code generation and linking: running an unchanged program again takes 0.07 s instead of 1.2 s. Builds that write more than the executable (`--explain`, `--pgo`, `--size-report`, `--timings`, `--sbom`, `--provenance`, `--cluster-manifest`, C libraries and Python modules) always run, and `DOVY_FINGERPRINT=0` turns the fingerprint off.
- **Determinism.** Every query is a pure function of its inputs: no clock, environment or iteration order of a hash map leaks into a result. This is what makes builds reproducible ([23.4](23-targets-and-execution.md#234-cross-compilation)) and cache entries shareable between machines.

## 21.4 Middle end

MIR makes ownership explicit, which is what allows the reference-count optimizations of [chapter 10](10-memory.md):

1. Lower `match` to decision trees and expressions to basic blocks.
2. Insert `dup` and `drop` precisely, at last use.
3. Infer borrowed parameters; cancel `dup`/`drop` pairs; specialize drops.
4. Pair a `drop` of a unique object with a following allocation of the same size (reuse).
5. Choose atomic or plain counts from shareability.
6. Mark types that need the cycle collector.

Release builds then specialize generics, devirtualize using whole-program knowledge of implementations, and inline.

### The MIR verifier

Every pass that changes MIR is followed, in the compiler's own debug builds and in its test suite, by a verifier that is independent of the passes and of every backend. It checks, on every control-flow path, including unwinding edges:

- every owned value is dropped or moved exactly once, and never used after;
- a borrowed value is used only while the value it borrows from is alive and unchanged;
- an `inout` place is reached only through its parameter for the duration of the call;
- a `dup` and `drop` pair removed by an optimization had no observable effect between them: no `close()` could have run, and no count could have been observed;
- a count is atomic exactly where the type is shareable;
- every operation that can fail (overflow, bounds, conversion) has its check or a recorded proof that it cannot fail.

A pass that breaks an invariant is a compiler bug reported with the pass, the function and the path, before any code is generated. Release builds of the compiler can run it with `--verify-mir`.

### A formal model

The ownership rules of 10.11 and 10.12, the transfer of a task's result, trial deletion and the destruction order are written as a formal model, kept in the repository and model-checked on every change to it. The model is the reference: the runtime's stress tests replay the interleavings the model explores, and a disagreement is a bug in one of them.

## 21.5 Generics

Generic code is specialized: each instance is compiled for its type arguments, so a `List<f64>` loop runs as fast as one written for `f64` ([Q10](decisions.md#q10)). Specialization is controlled so that it cannot grow without bound:

- **Instances are shared by representation.** Two instances whose bodies would compile to the same code share one body: type arguments that are both class references, or values of the same layout used only through their layout, give one instance. Drops and trait calls that differ go through the type's descriptor, so sharing never changes behaviour. This is decided on MIR, after the body is checked, and costs nothing at run time where the code was identical anyway.
- **A bound on depth.** An instance whose type arguments nest more than 64 levels deep, which only polymorphic recursion can produce, is a compile error that shows the chain of instances. Such code is written with `any Trait` instead.
- **A report.** `--explain` lists, per generic function, the number of instances, the size of each, and those shared. The size of the largest instances is a tracked metric of the benchmark suite ([27.9](27-performance.md#279-benchmark-gates)).
- **Dev builds** compile each instance once and cache it per instantiation, so a type used in many places costs one compilation. Release builds then inline and optimize each instance on its own.
- **Across a dynamic library**, instances are compiled in the library for the types the library uses, and in the caller for the rest ([23.9](23-targets-and-execution.md#239-libraries-dynamic-linking-and-plugins)).

## 21.6 Representation

| Thing | Representation |
|---|---|
| Value | Its fields, inline |
| Class reference | Pointer to a header (count, type descriptor) followed by fields; parent fields first |
| Trait object | Pointer to the object plus pointer to the method table for that trait |
| `T?` | Tag in spare bits, or a null pointer for references |
| Enum | Tag plus the largest variant; spare bits used when available |
| `String` | Pointer, length; short strings stored inline |
| `List<T>` | Pointer to a counted buffer, length, capacity |
| `Map<K, V>` | Open-addressing table over an insertion-ordered entry array |
| Closure | Function pointer plus pointer to captured values |
| `Task<T>` | Handle to the fiber's result slot |

The internal calling convention and layouts are not stable. The stable boundaries are the C ABI (`@Export`, `@Layout(C)`) and the package source format.

## 21.7 Runtime

- **Scheduler.** Work-stealing, with one carrier thread per core and one run queue per thread.
- **Fiber stacks.** Each fiber gets a reserved virtual stack; physical memory is committed as it is used ([Q8](decisions.md#q8)). On Linux and macOS compiled code tests the stack at the start of each function and stacks need no guard page ([9.6](09-errors.md), [11.1](11-concurrency.md)); on Windows each has one.
- **I/O.** `io_uring` on Linux, for sockets and files (with registered buffers, and direct I/O when a file is opened with it), with `epoll` and the I/O thread pool as the fallback for older kernels, `kqueue` on macOS, IOCP on Windows. Buffers are reference-counted `Bytes` slices, so data is not copied between the kernel, the parser and the handler ([27.10](27-performance.md#2710-web-and-io)).
- **Preemption.** Fibers yield at I/O, at `await`, at lock and channel operations, and at a check on every loop back-edge and function entry ([11.1](11-concurrency.md#how-fibers-are-scheduled)).
- **Timers.** A hierarchical timer wheel per thread.
- **Foreign calls.** On the carrier thread's own stack, with a replacement carrier started when a call runs long.
- **Allocator.** Per-thread free lists with size classes; large objects from the OS, page-aligned, on huge pages when asked for ([17.10](17-standard-library.md#1710-files-bytes-and-memory-for-systems-software)). Allocations charged to a `memory.Budget` are counted against it.
- **Cycle collector.** Per fiber, trial deletion over candidate objects.
- **Failures.** A failure is returned, not unwound. Every Dovy function uses the platform's C convention and returns its failure, or null, first, with its scalar result after it; after each call the caller tests the failure (one compare and a branch the code layout marks as unlikely) and goes to the handler that runs its cleanups, or returns the failure in turn. The same convention serves both backends, so code from Cranelift and LLVM calls each other directly (mixed builds, 21.8), and LLVM sees every path a failure takes and optimizes around it. No runtime unwinder exists, so no frame is resumed behind the optimizer's back and nothing is written per architecture. The runtime makes the failure and its stack trace where it happens, walking the frame pointers that compiled code keeps. Debuggers and profilers read the platform's unwind tables, which are emitted as well.

The runtime is linked statically. An empty program is a few hundred kilobytes.

## 21.8 Three backends, one behaviour

No single code generator serves every goal of Dovy. Cranelift compiles an order of magnitude faster than LLVM but optimizes far less (little auto-vectorization, no inlining across functions, no profile-guided optimization) and targets only x64, arm64, RISC-V and s390x. LLVM optimizes as well as any compiler and reaches WebAssembly, embedded chips and the GPU instruction sets, but is slow to run. Neither knows what a tensor is. Dovy therefore uses each where it is best, behind one interface, as Rust, Swift and Julia do in part:

| Backend | Used for | Why |
|---|---|---|
| **Cranelift** | Dev builds of native tier-1 and tier-2 targets, `dovy run --watch`, the REPL, the JIT of hot reload, and compile-time code that runs often enough to be worth compiling ([chapter 13](13-annotations-and-comptime.md)) | Build speed: the dev-build target of under a second for a one-function change ([goal 4](../SPEC.md#goals)) is out of reach with LLVM |
| **LLVM** | Release builds at full optimization with whole-program optimization and PGO ([27.3](27-performance.md#273-the-release-backend)); every build of WebAssembly, tier-3 and embedded targets (`thumbv7em`, `riscv32`, the `freestanding` profile of [23.8](23-targets-and-execution.md#238-running-without-the-runtime)); the last step of the MLIR path | Peak speed and reach |
| **MLIR** | Tensor expressions and graphs ([27.6](27-performance.md#276-tensors)), `@Kernel` functions ([27.7](27-performance.md#277-gpu-programming)), automatic differentiation of tensor code ([27.8](27-performance.md#278-automatic-differentiation)), and sharded tensors over many devices ([29.10](29-distributed-execution.md#2910-data-parallel-work-on-a-cluster)) | Fusion, tiling and layout choices need a representation that still knows the operations are tensor operations; MLIR's `linalg`, `vector`, `gpu` and `spirv` dialects are that representation, shared with the rest of the ML compiler world |

### How the MLIR path works

- MIR marks tensor operations and kernel bodies as regions. The MLIR backend receives those regions, already type-checked and with their ownership decided, in two dialects of Dovy's own: `dovy.tensor` (whole-tensor operations with their shapes, constant or symbolic) and `dovy.kernel` (the restricted kernel language of 27.7).
- They are lowered through `linalg` for fusion, tiling and layout selection, then to `vector` and `scf` for CPU code, which leaves through LLVM IR into the same object file as the rest of the program, or to `gpu` with `nvvm` (PTX for CUDA), `rocdl` (AMDGPU code for ROCm) and `spirv` (Vulkan; translated at build time to Metal Shading Language and WGSL for Metal and WebGPU).
- Heavy operations still call the vendor libraries (27.6): the MLIR path decides around them, fusing the element-wise work before and after a matrix product into its epilogue where the library allows it.
- The same lowering serves graphs built at run time: their fused kernels are compiled ahead of time from the operation patterns the program can produce, so the shipped program generates no CPU code ([23.1](23-targets-and-execution.md#where-compilation-at-run-time-does-appear)).
- Sharded tensors (29.10) are lowered with MLIR's sharding and mesh dialects, which insert the collectives.
- Export: a tensor function can be written out as StableHLO with `dovy build --emit stablehlo`, for accelerators whose toolchains take it (TPUs and other NPUs). Such targets are tier 3 until a vendor backend is maintained.

### The backend interface

Every backend implements one Rust trait in `dovy_codegen`. It receives MIR after the ownership passes and the MIR verifier, and must:

- keep every decision MIR already made: evaluation order, overflow and bounds checks, failure messages, reference-count operations, layout and calling convention. A backend may optimize only what is unobservable;
- use the one calling convention of 21.7, with failures returned first, emit the preemption points of [11.1](11-concurrency.md#111-fibers), keep frame pointers for stack traces, and emit debug information (DWARF or CodeView) for every function it compiles;
- produce object code that links with the code of the other backends, since one binary mixes them: Cranelift or LLVM for the program, MLIR for its kernels and fused loops;
- declare what it supports (targets, features such as `Simd` widths or tail calls), so that a build fails with a clear error, never with wrong code, when a backend is asked for something it lacks.

**Status:** the interface is the `Backend` trait of `dovy_codegen`, with the C calling-convention planner shared by every backend; Cranelift and LLVM implement it. `dovy build --release` and `dovy run --release` compile with LLVM: MIR is written as LLVM IR, optimized at `-O3` by `clang` 15 or later (found as `DOVY_CLANG` or on the `PATH` until the toolchain is bundled), and linked with the runtime as in dev builds. A failure in release code is returned, not unwound: a Dovy function returns its failure first and its result after it, and each caller tests it, so LLVM sees every path a failure takes and optimizes around it. Stack traces stay those of dev builds: functions keep frame pointers and make no tail calls, and the trace table is built from the line table and the inlined-call records of LLVM's own DWARF, so a function LLVM inlined still shows as its own frame, called from the line that called it. The whole conformance suite runs in both build modes and must print the same bytes, stack traces included. Both backends now share that calling convention, so their code can call each other directly. Since then: `--size-report`, mixed builds, PGO, `--explain`, and the reference interpreter (21.8's "One behaviour"). A release build of more than 1,500 MIR statements is split into parts compiled at once, one per core and at most eight, the largest functions first, each to the lightest part (`DOVY_UNITS` sets the most parts, 1 turns it off): each part also receives, as `available_externally`, a copy of every function of the other parts that is small (80 MIR statements or fewer) or `@Inline`, so it inlines what a whole build would and none of the copies reaches its object. The parts share their data and trace tables as the parts of a mixed build do. Builds with `--explain`, a profile or `@Hot` functions stay whole. Over the benchmark suite the split changes no run time beyond the machine's noise; the build of the regular-expression benchmark went from 1.8 s to 0.6 s, and a cluster test of 384,000 statements from 565 s of code generation to 169 s. A part whose IR passes 8 MB is compiled from IR to an object without assembly text, with the trace table added as module-level assembly to the same IR compiled again: `clang` 18's assembler takes time that grows faster than the text to read the DWARF range lists of a large module (60 s for one part of 25 MB that `clang` writes as an object in 11 s), and with it the cluster test builds in 63 s. Still to come: the runtime split into components, and the WebAssembly and embedded targets.

### Mixed builds

The cache is per function and per backend, so a dev build can mix them:

- **Optimized dependencies.** `[profile.dev] deps = "release"` in `dovy.toml` compiles dependencies once with LLVM and caches them, and the project's own code with Cranelift: fast edits, fast libraries.
- **Hot functions.** `@Optimize` on a function, or the functions a recorded profile marks hot, are compiled with LLVM even in dev builds, in the background, and swapped in by hot reload when ready.
- Tensor and kernel code always goes through MLIR, in both build modes, with fewer passes in dev builds.

**Status:** mixed builds work for native targets. `@Optimize` functions (with their lambdas) and, under `deps = "release"`, the functions of dependencies and of the standard library are compiled by LLVM; the rest by Cranelift; the two objects are combined into one and call each other directly, through the shared calling convention of 21.7. Data that must exist once (method tables, type information, `lazy let` cells) is defined by the Cranelift part and named for the other; each part has its own trace table, and the runtime reads the list of them, so a stack trace crosses the backends. The conformance suite runs a third time with the standard library compiled by LLVM, and must print the same bytes. Still to come: caching the dependencies' code between builds, the profile-driven choice of hot functions with swapping by hot reload, and Windows (which waits for the bundled toolchain); a build where `clang` is missing compiles everything with Cranelift.

### One behaviour

All three consume the same MIR after the same ownership passes. Everything observable (overflow, bounds, evaluation order, failure messages) is decided before code generation. The test suite runs every test in both build modes and compares output byte for byte, a fuzzer generates programs and compares the builds, and the reference interpreter over MIR is the judge when they disagree. Tensor and kernel results are compared against the CPU reference within the tolerance their element type allows, which the conformance suite states per operation; integer and exact operations must agree exactly.

**Status:** the conformance suite runs in three modes (dev, release, and dev with the standard library compiled by LLVM) and must print the same bytes in each, stack traces included. A differential test generates random programs (integer arithmetic at the edges of its range with its overflow and division checks, branches, bounded loops, calls between functions marked `@Optimize` at random so the dev build is mixed, lists indexed in and out of range, strings) and requires dev and release builds to agree on output, status and failure text; 162 programs agree, 12 run with every test run, and `DOVY_DIFF_SEED` and `DOVY_DIFF_PROGRAMS` run more. The reference interpreter over MIR is the `dovy_interp` crate, run by the hidden `dovy interpret`. It runs the MIR before optimization, with memory as separate blocks (each allocation, each call's locals, each constant), so a read outside a block, through a freed one or past a list's end is a fault where compiled code would read whatever is there; and it models the runtime from its specification: reference counts with the runtime's bits, destruction as a work list, the cycle collector's trial deletion through the same trace functions, `lazy let`, failures and their stack traces. It runs fibers too, each on a thread of its own that runs only while it holds a baton, so exactly one fiber runs at a time and the scheduler alone decides which: at start, `await`, `sleep`, locks, `waitUntil`, `lazy let` and the preemption polls, as the runtime does. Time is virtual (it advances with the statements run, and jumps to the next deadline when every fiber waits), so sleeps and timeouts are exact and a program runs the same way every time. With `DOVY_SCHEDULE_SEED`, the scheduler picks among the ready fibers, and preempts, at random, the same way for the same seed: a test can run a concurrent program under many interleavings, and replay the one that went wrong. It agrees with dev builds on 78 of the suite's 86 run-pass programs, byte for byte, failures, deadlocks and stack traces included, and every program with fibers runs again under four random schedules, which must not change what it prints; it also agrees on the random programs. C calls are the one thing it does not model yet; it reports them as unsupported instead of guessing, and the suite lists those programs.

### What is given up

- The `dovy` tool stays one static binary with Cranelift and LLVM. MLIR is large and only tensor and GPU code needs it, so it ships as a toolchain component fetched the first time a project imports `tensor` or `gpu`, pinned to the compiler's version ([18](18-tooling.md)).
- MLIR and LLVM are C++ projects that change their interfaces often. Dovy pins one version of each per compiler release, uses MLIR through its stable C API, and upgrades them together on the release cadence of [26](26-evolution.md), with the benchmark gates of 27 deciding whether an upgrade ships.

## 21.9 Testing the compiler

| Layer | Method |
|---|---|
| Parser | Round-trip tests; every syntax error has a recorded message; fuzzing for termination, bounded recursion and bounded memory on malformed input |
| Type checker | A corpus of accepted and rejected programs with expected diagnostics |
| Code generation | Run-pass tests in both build modes, compared byte for byte; tensor and kernel results against the CPU reference within each operation's stated tolerance; differential fuzzing; a reference interpreter over MIR that every backend must agree with |
| Memory model | Leak and count checks after every test; the MIR verifier after every pass; the formal model of 21.4; address and thread sanitizers on the runtime |
| Concurrency | Schedule exploration; stress tests |
| Whole system | The standard library's own tests; real migrated projects |

## 21.10 Platforms

Tier 1 (tested on every change) is every major native platform, macOS, Linux and Windows on x64 and arm64, plus `wasm32-wasi` and `wasm32-web`, as [chapter 23](23-targets-and-execution.md#232-native-targets) requires. Musl and mobile targets follow. WebAssembly output goes through LLVM in both build modes, and GPU code through MLIR (21.8). The full list, the tiers and the WebAssembly design are in [chapter 23](23-targets-and-execution.md).

## 21.11 Self-hosting

Rewriting the compiler in Dovy is not a goal before 1.0. The standard library, the test framework and the migrators' output are the proving ground for the language.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
