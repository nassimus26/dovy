# 21. Implementation architecture

[Back to the index](../SPEC.md)

The compiler is written in Rust, with Cranelift for dev builds and LLVM for release builds. *(Locked)* The rest is **Locked** as well.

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
         ┌───────┴────────┐
         ▼                ▼
     Cranelift           LLVM
     (dev, REPL)         (release)
         │                │
         └───────┬────────┘
                 ▼
     object files + debug info ─► linker ─► one static binary (program + runtime)
```

## 21.2 Crates

| Crate | Responsibility | Main dependency |
|---|---|---|
| `dovy_syntax` | Lexer, hand-written parser with error recovery, lossless syntax tree | `logos`, `rowan` |
| `dovy_hir` | Name resolution, type inference and checking, trait resolution, exhaustiveness, shareability | `salsa` |
| `dovy_comptime` | Interpreter for compile-time code | |
| `dovy_mir` | Ownership IR and its passes | |
| `dovy_codegen_cranelift` | Dev backend and REPL JIT | `cranelift` |
| `dovy_codegen_llvm` | Release backend | `inkwell` |
| `dovy_runtime` | Allocator, counts, cycle collector, fibers, scheduler, I/O | |
| `dovy_std` | Standard library, mostly written in Dovy | |
| `dovy_cli` | The `dovy` command, build graph, cache, package manager | |
| `dovy_lsp`, `dovy_dap`, `dovy_fmt`, `dovy_doc` | Editor and documentation tools | `tower-lsp` |
| `dovy_ffi_c`, `dovy_ffi_py`, `dovy_ffi_rust`, `dovy_ffi_java` | Binding generators and bridges | `libclang` |
| `dovy_migrate_java`, `dovy_migrate_py`, `dovy_migrate_php`, `dovy_verify` | Migrators and the verification harness | |

## 21.3 Front end

- **Incremental from the first commit.** Each fact (the signature of a function, the layout of a type, the body's type-check result) is a cached query, recomputed only when its inputs change. A change inside a function body re-checks that function alone.
- **One front end for the compiler and the editor.** The language server runs the same queries, so the two cannot disagree.
- **Error-tolerant parsing.** The parser always produces a tree, so the editor works on incomplete code.
- **Type checking** is bidirectional and local to a function body. Parameter types and the return types of `pub` functions are written; an inferred return type is its own cached query, so once it is known, functions are checked independently and in parallel.

## 21.4 Middle end

MIR makes ownership explicit, which is what allows the reference-count optimizations of [chapter 10](10-memory.md):

1. Lower `match` to decision trees and expressions to basic blocks.
2. Insert `dup` and `drop` precisely, at last use.
3. Infer borrowed parameters; cancel `dup`/`drop` pairs; specialize drops.
4. Pair a `drop` of a unique object with a following allocation of the same size (reuse).
5. Choose atomic or plain counts from shareability.
6. Mark types that need the cycle collector.

Release builds then specialize generics, devirtualize using whole-program knowledge of implementations, and inline.

## 21.5 Generics

Release builds specialize every generic function per type. Dev builds also specialize, with results cached per instantiation ([Q10](decisions.md#q10)); sharing one compiled body across types is a later optimization of build time.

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
- **Fiber stacks.** Each fiber gets a reserved virtual stack with a guard page; physical memory is committed as it is used ([Q8](decisions.md#q8)).
- **I/O.** `io_uring` on Linux with `epoll` as the fallback for older kernels, `kqueue` on macOS, IOCP on Windows. Buffers are reference-counted `Bytes` slices, so data is not copied between the kernel, the parser and the handler ([27.10](27-performance.md#2710-web-and-io)).
- **Preemption.** Fibers yield at I/O, at `await`, at lock and channel operations, and at a check on loop back-edges.
- **Timers.** A hierarchical timer wheel per thread.
- **Foreign calls.** On the carrier thread's own stack, with a replacement carrier started when a call runs long.
- **Allocator.** Per-thread free lists with size classes; large objects from the OS.
- **Cycle collector.** Per fiber, trial deletion over candidate objects.
- **Failures.** Dovy functions use a calling convention that keeps no register across a call that fails, so unwinding needs no register restore: the runtime walks the frame pointers and resumes the first frame whose call has a handler in the compiler's table, which runs that frame's cleanups and raises again. Frames with nothing to clean up cost nothing. Debuggers and profilers read the platform's unwind tables, which are emitted as well.

The runtime is linked statically. An empty program is a few hundred kilobytes.

## 21.8 Two backends, one behaviour

Both backends consume the same MIR after the same ownership passes. Everything observable (overflow, bounds, evaluation order, failure messages) is decided before code generation. The test suite runs every test in both modes and compares output, and a fuzzer generates programs and compares the two builds.

## 21.9 Testing the compiler

| Layer | Method |
|---|---|
| Parser | Round-trip tests; every syntax error has a recorded message |
| Type checker | A corpus of accepted and rejected programs with expected diagnostics |
| Code generation | Run-pass tests in both backends; differential fuzzing |
| Memory model | Leak and count checks after every test; address and thread sanitizers on the runtime |
| Concurrency | Schedule exploration; stress tests |
| Whole system | The standard library's own tests; real migrated projects |

## 21.10 Platforms

Tier 1 (tested on every change) is every major native platform, macOS, Linux and Windows on x64 and arm64, plus `wasm32-wasi` and `wasm32-web`, as [chapter 23](23-targets-and-execution.md#232-native-targets) requires. Musl and mobile targets follow. WebAssembly output goes through LLVM in both build modes. The full list, the tiers and the WebAssembly design are in [chapter 23](23-targets-and-execution.md).

## 21.11 Self-hosting

Rewriting the compiler in Dovy is not a goal before 1.0. The standard library, the test framework and the migrators' output are the proving ground for the language.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
