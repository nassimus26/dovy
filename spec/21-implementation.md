# 21. Implementation architecture

[Back to the index](../SPEC.md)

Dovy has two compilers. The Rust compiler bootstraps the compiler written in Dovy in `src/compiler/` ([21.11](#2111-self-hosting)). Each stage must agree with the corresponding Rust stage. For example, the `selfhost` test compares their syntax trees. The architecture has three code generators fed by one MIR: Cranelift for dev builds, the REPL and the JIT of hot reload; LLVM for release builds, WebAssembly and every other target Cranelift lacks; and MLIR for tensor graphs and GPU kernels. *(Locked)* The rest is **Locked** as well. Why three, and what each must do, is in [21.8](#218-three-backends-one-behaviour).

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
| `marks(program)` | `check` of the marked functions and of what they reach; the implementations and overrides of the methods they call | What one of them calls, or gives to a call, changes ([34.1](34-effects.md#341-the-rule)) |
| `lockOrder(program)` | `effects` and the calls made under each object lock | An edge appears or disappears |
| `layout(type)` | The type's fields; `layout` of their types | A field changes |
| `mir(instance)` | `check(fn)`; `layout` of the type arguments | Either changes |
| `object(instance)` | `mir(instance)`; target and build profile | Either changes |

- **Early cut-off.** A query whose result is unchanged after recomputation does not invalidate what reads it. Editing a body that keeps its signature, its inferred return type and its effects re-checks and recompiles that function alone.
- **Whole-program facts are queries too.** `lockOrder` and devirtualization read only the summaries they need (edges and implementation lists), so a body edit that keeps them does not re-run them.
- **Checked dependencies.** In the compiler's debug builds, each query records what it read, and a test rebuilds every project of the conformance suite from scratch after random edits and compares the result with the incremental build, byte for byte.
- **Status.** Incremental checking is in the front end (`dovy_hir::incremental` and `dovy_hir::effects`).
  - `parse(file)` is cached by the file's text. `check(fn)` and `effects(fn)` are reused while what they read holds.
  - `object(instance)`: in dev builds each function's machine code is kept on disk, keyed by the hash of its IR. Moving code to other lines reuses it, and stack traces still give the right lines. The cache stays under 512 MB. `DOVY_CACHE=0` turns it off.
  - `signature(item)`, `resolve(item)` and `layout(item)`: changing a function's header, adding or renaming a function, or changing a type's fields re-checks only the bodies whose text names what changed, those that handle a type that holds it (`make() == make()` reads every field, and a lambda given as an `any Sink` is held to the method of `Sink`), and those with errors.
  - A random-edit test compares every incremental result with a check from scratch.
  - `build(program)`: a fingerprint of everything an executable is made from (sources, options, the compiler, C headers and libraries, embedded files). When nothing changed, `dovy build` and `dovy run` skip straight to running: 0.07 s instead of 1.2 s. `DOVY_FINGERPRINT=0` turns it off.
  - `dovy build --timings` prints how long each phase took.
  - Not yet: `mir(instance)`. Lowering takes about 2% of a build today, so it waits (Phase 7). The next gain for dev builds is linking in process ([23.4](23-targets-and-execution.md#234-cross-compilation)).
- **Determinism.** Every query is a pure function of its inputs: no clock, environment or iteration order of a hash map leaks into a result. This is what makes builds reproducible ([23.4](23-targets-and-execution.md#234-cross-compilation)) and cache entries shareable between machines.

### Inferred summaries

A signature says what a function takes and gives, and type checking reads nothing else of it ([2.17](02-types.md#217-type-inference)). Some proofs need more than that. What they need is inferred from the body and called a **summary**. One rule holds for all of them:

- **A summary never changes a type**, a choice of overload or what a program computes. It only answers a proof: one the program asked for with a mark or a condition, or one that every program gets, such as the lock proofs of 11.6. So a change inside a body can make such a proof fail at a caller, and the error names the path to the cause; it never makes a caller mean something else.
- **A summary is a query**, with early cut-off: a body edit that leaves it unchanged re-checks nothing else.
- **At a package boundary** the summary is computed into the package's metadata, never written by hand. A change of one in a `pub` function is reported when two versions are compared ([33.5](33-costs-states-compatibility.md#335-compatibility-checked-by-the-compiler)). An author who promises it writes the mark, which is part of the signature.

| Summary | Used by |
|---|---|
| May park, and which parameters it may call | Object locks ([11.6](11-concurrency.md#116-shared-class)), `@NoSuspend` ([34](34-effects.md)), stages of a distributed pipeline that may run again ([29.10](29-distributed-execution.md)) |
| Locks taken | Lock order ([11.6](11-concurrency.md#116-shared-class)) |
| May allocate, may fail | `@NoAlloc`, `@NoFail` ([34](34-effects.md)) |
| Costs | `dovy check --costs`, `@NoCopy` ([33.1](33-costs-states-compatibility.md#331-costs-made-visible)) |
| What a private function ensures | Facts about its result ([32.6](32-facts.md#326-across-functions-requires-and-ensures)) |
| Whether a constraint's `isValid` is pure | Constraints checked at compile time ([24.1](24-conveniences.md)) |
| Ambient values it reads | Views ([30.2](30-user-interfaces.md)) |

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
- a local is read only where some path has set it;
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
- **Preemption.** A program that starts fibers polls at function entry and loop back-edges, and not at the entry of a short function that is on no cycle of calls. Counted loops may poll once per 1,024 iterations. Programs that start no fibers omit these polls ([27.4](27-performance.md#274-checks-that-cost-nothing-in-hot-loops)). Yielding does not deliver cancellation ([11.4](11-concurrency.md#114-cancellation-and-timeouts)).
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
| **LLVM** | Release builds at full optimization with whole-program optimization and PGO ([27.3](27-performance.md#273-the-release-backend)); every build of WebAssembly, tier-3 and embedded targets (`thumbv7em`, `riscv32`, the `freestanding` profile of [23.8](23-targets-and-execution.md#238-embedded-and-freestanding-programs)); the last step of the MLIR path | Peak speed and reach |
| **MLIR** | Tensor expressions and graphs ([27.6](27-performance.md#276-tensors)), `@Kernel` functions ([27.7](27-performance.md#277-gpu-programming)), automatic differentiation of tensor code ([27.8](27-performance.md#278-automatic-differentiation)), and sharded tensors over many devices ([29.10](29-distributed-execution.md#2910-data-parallel-work-on-a-cluster)) | Fusion, tiling and layout choices need a representation that still knows the operations are tensor operations; MLIR's `linalg`, `vector`, `gpu` and `spirv` dialects are that representation, shared with the rest of the ML compiler world |

### How the MLIR path works

- MIR marks tensor operations and kernel bodies as regions. The MLIR backend receives those regions, already type-checked and with their ownership decided, in two dialects of Dovy's own: `dovy.tensor` (whole-tensor operations with their shapes, constant or symbolic) and `dovy.kernel` (the restricted kernel language of 27.7).
- They are lowered through `linalg` for fusion, tiling and layout selection, then to `vector` and `scf` for CPU code, which leaves through LLVM IR into the same object file as the rest of the program, or to `gpu` with `nvvm` (PTX for CUDA), `rocdl` (AMDGPU code for ROCm) and `spirv` (Vulkan; translated at build time to Metal Shading Language and WGSL for Metal and WebGPU).
- Heavy operations still call the vendor libraries (27.6): the MLIR path decides around them, fusing the element-wise work before and after a matrix product into its epilogue where the library allows it.
- The same lowering serves graphs built at run time: their fused kernels are compiled ahead of time from the operation patterns the program can produce, so the shipped program generates no CPU code ([23.1](23-targets-and-execution.md#where-compilation-at-run-time-does-appear)).
- Sharded tensors (29.10) are lowered with MLIR's sharding and mesh dialects, which insert the collectives.
- **Status.** The first part of this path works for `@Fused` functions (27.6), in both compilers (`src/compiler-rs/dovy_hir/src/fused.rs`, `src/compiler/src/hir/fused.dovy`). Each function is read as a graph of `dovy.tensor` operations and written out in MLIR's generic form (`target/<profile>/mlir/<symbol>.tensor.mlir`). It is lowered to a `linalg.generic` over 1-D strided buffers (when a result ends in `sum()` or `mean()`, to one over groups of 8 elements, or of 16 `f32`s for a processor with AVX-512, which adds each lane to its own sum, and one over the elements left; for sums along an axis or by the rows of ragged tensors, to these loops for each row, or to one that adds each item of several elements to its row's sums), then compiled by `mlir-opt` (linalg to loops, then to the LLVM dialect), `mlir-translate` and `clang -O3 -ffp-contract=off`, for the processor of `--cpu` in a release build, into an object the linker adds. The kernel computes `exp` and `tanh` of `f32` by the polynomials the `tensor` package uses on vector lanes (Cephes' single-precision forms, within 2 ulp), and `log` (Cephes' `logf`, within 1 ulp, subnormals included) and `log1p` (within 3 ulp) by polynomials of its own, written as `arith` operations with the constants by their bits, so the loop vectorizes. `sin` and `cos` of `f32` are computed in `f64` (the argument less the nearest multiple of pi/2, then fdlibm's polynomials, within 1 ulp) below 2^28; the kernel returns whether an argument was beyond, and the function then runs its loop, where the C library computes those elements. The functions of `f64` call the C library, as the prelude does. The tools are found in `DOVY_MLIR`, then in the toolchain component of the compiler's version, then as LLVM tools (`~/.dovy/toolchains/llvm` or `PATH`), then beside clang; `DOVY_NO_MLIR` turns them off. Without them a stub object reports the kernel missing. Kernels take this path when a build runs with `DOVY_KERNELS=mlir`, in both compilers (`dovy_codegen_gpu/src/mlir.rs`, `gpucode/mlir.dovy`). A kernel is written in the `dovy.kernel` dialect, which `dovy_codegen_gpu/dialect/dovy_kernel.mlir` declares to MLIR, so `mlir-opt` refuses a kernel whose operations do not fit together. This path needs the tools of LLVM 18 or later, and a build says so with older ones; MLIR's language for dialects changed in LLVM 19 and 20, and the compilers write the declaration as the `mlir-opt` they found reads it. It is then lowered to the `gpu`, `arith` and `llvm` dialects, `mlir-opt` takes those to `nvvm` or `rocdl`, and `mlir-translate` gives the LLVM IR that becomes PTX and AMD code objects. Kernels keep the same checks and give the same results by either path, and the PTX has about as many instructions. Without `DOVY_KERNELS`, kernels go straight to LLVM IR, which needs no MLIR tools and builds faster. Matrix products on the CPU stay with the `tensor` package's own kernels: on one core with AVX-512, MLIR's `linalg.matmul` of two 512 by 512 `f32` matrices, tiled for the caches and vectorized with fused multiply-adds, does 28 billion multiply-adds a second against their 75. The other products stay there for the same reason, measured the same way: a batch of 64 products of 64 by 64 matrices does 41 through MLIR against 57, and a 1024 by 1024 matrix by a vector, and a vector by it, do about 8 either way, held by memory. Kernels through `spirv` are not built: Vulkan's are written by Dovy's own backend.
- Export: a tensor function can be written out as StableHLO with `dovy build --emit stablehlo`, for accelerators whose toolchains take it (TPUs and other NPUs). Such targets are tier 3 until a vendor backend is maintained.

### The backend interface

Every backend implements one Rust trait in `dovy_codegen`. It receives MIR after the ownership passes and the MIR verifier, and must:

- keep every decision MIR already made: evaluation order, overflow and bounds checks, failure messages, reference-count operations, layout and calling convention. A backend may optimize only what is unobservable;
- use the one calling convention of 21.7, with failures returned first, emit the preemption points of [11.1](11-concurrency.md#111-fibers), keep frame pointers for stack traces, and emit debug information (DWARF or CodeView) for every function it compiles;
- produce object code that links with the code of the other backends, since one binary mixes them: Cranelift or LLVM for the program, MLIR for its kernels and fused loops;
- declare what it supports (targets, features such as `Simd` widths or tail calls), so that a build fails with a clear error, never with wrong code, when a backend is asked for something it lacks.

**Status.** Backends implement the `Backend` trait of `dovy_codegen`. Cranelift and LLVM both do.

- `--release` compiles with LLVM at `-O3`, through `clang` 15 or later (`DOVY_CLANG` or the `PATH`).
- Failures in release code are returned, not unwound, so LLVM can optimize around them.
- Stack traces match dev builds, inlined functions included.
- Both backends share one calling convention, so mixed builds call across directly.
- Large release builds are split into parts compiled at once, one per core (at most eight). `DOVY_UNITS` sets the limit. The regular-expression benchmark builds in 0.6 s instead of 1.8 s.
- The whole conformance suite runs in both modes and must print the same bytes, stack traces included.

Not yet: the runtime split into components, and the WebAssembly and embedded targets.

### Mixed builds

The cache is per function and per backend, so a dev build can mix them:

- **Optimized dependencies.** `[profile.dev] deps = "release"` in `dovy.toml` compiles dependencies once with LLVM and caches them, and the project's own code with Cranelift: fast edits, fast libraries.
- **Hot functions.** `@Optimize` on a function, or the functions a recorded profile marks hot, are compiled with LLVM even in dev builds, in the background, and swapped in by hot reload when ready.
- Tensor and kernel code always goes through MLIR, in both build modes, with fewer passes in dev builds.

**Status:** mixed builds work for native targets. `@Optimize` functions (with their lambdas) and, under `deps = "release"`, the functions of dependencies and of the standard library are compiled by LLVM; the rest by Cranelift; the two objects are combined into one and call each other directly, through the shared calling convention of 21.7. Data that must exist once (method tables, type information, `lazy let` cells) is defined by the Cranelift part and named for the other; each part has its own trace table, and the runtime reads the list of them, so a stack trace crosses the backends. The conformance suite runs a third time with the standard library compiled by LLVM, and must print the same bytes. Still to come: caching the dependencies' code between builds, the profile-driven choice of hot functions with swapping by hot reload, and Windows (which waits for the bundled toolchain); a build where `clang` is missing compiles everything with Cranelift.

### One behaviour

All three consume the same MIR after the same ownership passes. Everything observable (overflow, bounds, evaluation order, failure messages) is decided before code generation. The test suite runs every test in both build modes and compares output byte for byte, a fuzzer generates programs and compares the builds, and the reference interpreter over MIR is the judge when they disagree. Tensor and kernel results are compared against the CPU reference within the tolerance their element type allows, which the conformance suite states per operation; integer and exact operations must agree exactly.

**Status.** Two checks keep the build modes honest.

- The conformance suite runs in dev, release, and dev with the standard library compiled by LLVM, and must print the same bytes in each.
- A differential test generates random programs and requires dev and release builds to agree. `DOVY_DIFF_SEED` and `DOVY_DIFF_PROGRAMS` run more.

The reference interpreter (`dovy_interp`, run by the hidden `dovy interpret`) runs MIR before optimization:

- Memory is kept as separate blocks, so an out-of-bounds or use-after-free read is a fault instead of garbage.
- It models the runtime from its specification: reference counts, destruction, the cycle collector, failures and stack traces.
- Fibers run one at a time on virtual time, so a program runs the same way every time. `DOVY_SCHEDULE_SEED` explores other interleavings and replays a failing one.
- It agrees with dev builds on 78 of the suite's 86 programs, byte for byte.

Not yet: C calls, which it reports as unsupported.

### What is given up

- The `dovy` tool stays one static binary with Cranelift and LLVM. MLIR is large and only tensor and GPU code needs it, so it ships as a toolchain component that `dovy toolchain mlir` fetches, pinned to the compiler's version ([18](18-tooling.md)). A build never downloads it by itself: without it the same program runs with the same results, its `@Fused` functions as loops. The component has `mlir-opt`, `mlir-translate` and the libraries they load (`tools/packaging/build-mlir.sh`, 77 MB for Linux on x86-64), in `~/.dovy/toolchains/mlir-<version>`; releases have it for Linux and macOS on x86-64 and arm64, and for Windows on x86-64, all of LLVM 18 (`tools/packaging/get-mlir.sh`).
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

The compiler is written in Dovy as well as in Rust, as the opening of this chapter says: both build the conformance suite, and each status in this specification says which of the two has a feature. The standard library, the test framework and the migrators' output remain the proving ground for the language.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
