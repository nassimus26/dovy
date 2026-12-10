<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/dovy-logo-dark.svg">
    <img alt="Dovy" src="assets/logo/dovy-logo-light.svg" width="440">
  </picture>
</p>

# Dovy

**Write it like Python or Kotlin. Run it like C. Ship it as one file.**

*Readable or fast? Stop choosing: Dovy gives you both.*

Dovy is a statically typed, compiled language for code that has to be quick to write *and* fast to run: AI and numeric work, web services, and the systems underneath them. One language, from the first script to the production cluster.

- **Concise as a script.** Types are inferred, there is no boilerplate, no lifetimes to annotate and no garbage-collector pauses.
- **Native speed by design.** LLVM code generation, SIMD, tensors and GPU kernels are part of the language, and every change is benchmarked against C.
- **Safe without ceremony.** No null crashes and no data races, locks checked for deadlocks at compile time, and deterministic memory through reference counting.
- **Concurrency that scales out.** Lightweight fibers use every core, and the same model runs across machines.
- **One binary, any target.** Linux, macOS, Windows, WebAssembly and microcontrollers, shipping only the code the program actually uses.
- **Bring your code with you.** Verified migration from Java (Spring Boot, JPA) and Python, plus direct C interop, so existing systems move instead of being rewritten.

**Website:** [dovy.cc](https://dovy.cc), with interactive benchmark charts · **Author:** Nassim MOUALEK

[![Buy Me a Coffee](https://img.shields.io/badge/Buy%20Me%20a%20Coffee-support-FFDD00?logo=buymeacoffee&logoColor=black)](https://buymeacoffee.com/mknassim)

> **Status:** specification Draft 0.3, with an early compiler that builds native executables through Cranelift for a growing part of the language ([what works today](#implementation-status)). Throughout this page, ✅ means it works today, 🔄 that it is being built, and 🎯 that it is specified and planned. Every performance figure is a target, not a measurement.
>
> **Licence:** the compiler and tools are MIT or Apache 2.0; the specification and documentation are CC BY-NC-SA 4.0 ([details](#licence)).

## Why another new language?

Because today a team has to choose which half of a good language it wants.

- **Easy languages are slow or heavy.** Interpreted languages are pleasant to write and slow to run. Languages on a virtual machine run fast once warm, but they pay with start-up time, memory headroom, garbage-collection pauses and a runtime that must be installed next to the program.
- **Fast languages are hard.** Systems languages give native speed and predictable memory, but ask every developer to satisfy a borrow checker or manage memory by hand. Most application teams cannot afford that learning curve for business code.
- **Productivity lives in frameworks, not in the language.** Validation, configuration, dependency injection, serialization and HTTP endpoints usually come from large frameworks built on runtime reflection. They make startup slow, push errors from build time to run time, and stop programs from being compiled ahead of time.
- **Nobody rewrites a working system.** A new language is only adopted for new projects, because moving an existing code base means a manual rewrite that no business will pay for.

## Quick start

There are no prebuilt releases yet. With Rust 1.97 or newer and your platform's C toolchain ([details](docs/01-getting-started.md#1-build-the-tool)):

```bash
git clone https://github.com/nassimus26/dovy.git
cd dovy && cargo build && export PATH="$PWD/target/debug:$PATH"

dovy new hello && cd hello
dovy run                      # Hello, Dovy
```

`cargo build` builds the language alone; the database, the UI and the other modules are built only when asked for ([Building by module](docs/03-building-by-module.md)). `dovy run file.dovy` also works on a single file. This program compiles and runs today:

```kotlin dovy
enum Shape {
    Circle(radius: f64)
    Rect(width: f64, height: f64)
}

fun area(s: Shape): f64 = match s {           // exhaustive: a missing case is a compile error
    Circle(r) -> 3.14159 * r * r
    Rect(w, h) -> w * h
}

fun main() {
    let shapes = [Shape.Circle(1.0), Shape.Rect(2.0, 3.0)]
    let big = shapes.filter { area(it) > 5.0 }
    print("${big.count} of ${shapes.count} shapes are big")

    let total = async { shapes.fold(0.0) { acc, s -> acc + area(s) } }   // runs on another fiber
    print("total area: ${await total}")
}
```

```
1 of 2 shapes are big
total area: 9.14159
```

The result is a native executable with no virtual machine. [Getting started](docs/01-getting-started.md) covers building, checking, cross-platform targets and the debugger.

## What makes Dovy different

Dovy is designed to remove those trade-offs together:

| You usually choose between | Dovy gives you | Today |
|---|---|---|
| Readable code or fast code | Concise syntax, compiled ahead of time to machine code, with no virtual machine and no JIT warm-up | ✅ native code through Cranelift; 🎯 optimized release builds through LLVM |
| An easy language for AI or a fast one | Portable SIMD, tensors, GPU kernels for every vendor and automatic differentiation, all native and readable, with vendor GPU libraries called at full speed | 🎯 |
| Automatic memory or predictable memory | Reference counting optimized at compile time: no tracing collector, no collector pauses, no borrow checker | ✅ |
| Safety or an escape hatch | No null dereferences, no data races, no use after free, checked arithmetic, with `unsafe` blocks for the lowest layers | ✅ safe code; 🎯 `unsafe` |
| Simple concurrency or scalable concurrency | Millions of lightweight fibers, blocking-style code and structured concurrency. `async { }` starts a task where you want concurrency, but no function is ever marked `async`, so libraries never split into blocking and non-blocking versions | ✅ |
| Native binaries or portability | Native builds for macOS, Linux and Windows on x64 and arm64, plus WebAssembly for browsers and the edge, all cross-compiled from any machine | ✅ six native targets; 🎯 cross-compilation and WebAssembly |
| A small language or a productive one | Validation, serialization, configuration, dependency injection, HTTP controllers, checked SQL, caching and retries built in and resolved at compile time | 🎯 |
| A new language or your existing code | `dovy migrate` translates existing projects automatically and checks the result against the project's own tests | 🎯 |

The bet is that **automatic, verified migration** is what lets a new language reach real systems, and that **native performance with an easy language** is what makes the move worth it.

## A taste of where it is going

> 🎯 This service uses the built-in conveniences of [chapter 24](spec/24-conveniences.md), which arrive in Phase 2. The [quick start](#quick-start) shows what compiles today.

A complete web service: configuration, storage, an HTTP API, events, a scheduled job, logging and metrics, in one file. Words starting with `@` are annotations: the compiler reads them and generates the code they describe at build time, so nothing is looked up by reflection at run time.

```kotlin dovy
import log
import time.{Duration, Instant}

@Derive(Config)                                  // filled from config file, env vars and flags
value AppConfig(port: Int = 8080, @Name("database_url") db: String, keepDone: Duration = 30d)

@Provides fun config() = Config.load<AppConfig>()  // how the injector builds an AppConfig

@Derive(Json, Row)                               // JSON and SQL row mapping, generated
@Table("todos")
value Todo(@Id id: Int, @Length(1..200) title: String, done: Bool = false, doneAt: Instant? = null)

value TodoDone(id: Int, title: String)           // an in-process event

@Repository                                      // implementation generated
trait TodoRepo : Crud<Todo, Int> {               // find, all, insert, update, delete
    @Query("delete from todos where done and done_at < ?")  // SQL checked at build time
    fun purgeDoneBefore(time: Instant): Result<Int>
}

@Controller("/todos")                            // HTTP routes under /todos
@Component                                       // built by the injector
class TodoApi(repo: any TodoRepo) {
    @Get fun list(): Result<List<Todo>> = repo.all()             // GET /todos
    @Get("/{id}") fun find(id: Int): Result<Todo?> = repo.find(id)  // null becomes 404

    @Post                                        // POST /todos
    @Timed                                       // latency metric
    fun add(@Body todo: Todo): Result<Created<Todo>> {  // invalid body: 400
        let saved = repo.insert(todo)?           // `?` returns the error early
        log.info("todo created", id = saved.id)  // structured log
        Ok(Created(saved))                       // 201
    }

    @Patch("/{id}/done")
    fun complete(id: Int): Result<Todo?> {
        let todo = repo.find(id)? ?? return Ok(null)         // `??`: fallback for null
        let done = repo.update(todo.copy(done = true, doneAt = Instant.now()))?
        events.publish(TodoDone(done.id, done.title))        // handlers run on fibers
        Ok(done)
    }
}

@On(TodoDone) fun celebrate(e: TodoDone) = log.info("done: ${e.title}")  // event handler

@Every(1h)                                       // scheduled job; parameters injected
fun purge(repo: any TodoRepo, config: AppConfig) {
    match repo.purgeDoneBefore(Instant.now() - config.keepDone) {
        Ok(n)  -> log.info("purged old todos", count = n)
        Err(e) -> log.warn("purge failed", error = e)
    }
}

fun main(): Result<Unit> {
    let config = wire<AppConfig>()?              // wire<T>() builds T and its dependencies
    print("Todo service on http://localhost:${config.port}")
    Server(port = config.port, openapi = true, metrics = true).serve(wire<TodoApi>()?)
}
```

- **Configuration** comes from defaults, `config/app.toml`, the environment and the command line, validated at startup.
- **Invalid input** gets a 400 with every violation listed, from `@Length` alone.
- **The SQL** of `@Query` and of the generated `Crud` methods is checked against the schema at build time.
- **The dependency graph**, the routes, the event handlers and the schedule are resolved by the compiler. Nothing is discovered at run time.
- **Logs** are structured, with their fields kept as data; `@Timed` adds a latency histogram, served with the other metrics at `/metrics`.
- **The OpenAPI document** is generated from the same declarations.
- **REST with JSON is the default**; the same components can also be served as gRPC (from `import proto`) and GraphQL (schema derived from the types), see [24.5](spec/24-conveniences.md#what-a-service-speaks).

The result is one executable that starts in milliseconds, or, with one line in `dovy.toml`, an executable plus libraries loaded only when first used.

## Architecture

- **Compiler** ✅, in Rust, under [`crates/`](crates/): a lossless parser (`dovy_syntax`), name resolution and a bidirectional type checker with exhaustiveness and shareability checks (`dovy_hir`), a mid-level IR where reference counting is inserted and then optimized away (`dovy_mir`), and native code through Cranelift (`dovy_codegen_cranelift`). 🎯 LLVM for release builds and WebAssembly from Phase 2, and MLIR for tensors and GPU kernels from Phase 5, all three behind one backend interface ([21.8](spec/21-implementation.md#218-three-backends-one-behaviour)).
- **Runtime** ✅, a small library linked into each binary, not a virtual machine (`dovy_runtime`): the allocator, reference counts, a per-fiber cycle collector, fibers on a multi-threaded scheduler, channels, timers and blocking I/O on I/O threads. 🎯 Work stealing, time slices and `io_uring`, `kqueue` and IOCP networking ([11.1](spec/11-concurrency.md#111-fibers)).
- **Memory model** ✅: values are copied (copy-on-write for collections), objects are reference counted, and the compiler removes most count updates through borrowing, moves and reuse. Cycles are collected per fiber with no global pause, and shared objects must be acyclic or use `weak`. Why this is memory safe without a borrow checker, case by case: [10.11](spec/10-memory.md#1011-why-safe-code-is-memory-safe-without-a-borrow-checker); compared with ownership and borrowing: [Memory without a garbage collector](docs/02-memory-model.md).
- **Tests**: a [conformance suite](tests/conformance/) of programs with their exact expected output, and every example in the specification is parsed on every change.

## The ambition: the best language for AI, the web and mathematics

> 🎯 Everything in this section is specified and planned, not built yet. [Implementation status](#implementation-status) says when each part lands.

Dovy is not meant to be a decent alternative. It is meant to be the best choice for its three lead domains, in speed and in readability at the same time. If it is not faster than the established languages of AI, mathematics and the web, it has failed. That is written into the specification as a rule: the targets are normative, a benchmark suite runs on every change, and a release that misses a target or slows down by more than 2% does not ship ([chapter 27](spec/27-performance.md)).

### AI

Models, their GPU kernels and their gradients are written in one readable language and compiled together, so nothing runs through an interpreter or a second runtime.

```kotlin dovy
@Kernel
fun gelu(x: GpuSlice<f32>, y: inout GpuSlice<f32>) {
    let i = thread.global.x
    if i < x.count { y[i] = 0.5 * x[i] * (1.0 + tanh(0.7978845 * (x[i] + 0.044715 * x[i] ** 3))) }
}

@Differentiable
fun loss(w: Tensor<f32>, x: Tensor<f32>, y: Tensor<f32>): f32 = (((x @ w).relu() - y) ** 2).mean()

let (l, dw) = valueAndGrad(loss)(w, batch.x, batch.y)
```

- `Tensor` on the CPU and the GPU, with element-wise chains fused into one kernel.
- `@Kernel` compiles the same Dovy code for CUDA, ROCm, Metal, Vulkan and WebGPU.
- cuBLAS, cuDNN, NCCL, Metal Performance Shaders and other vendor libraries are called directly, at their own speed, with no copies.
- `@Differentiable` generates gradients at compile time; the `ml` package adds layers, optimizers and distributed training.
- Existing models and frameworks stay usable through interop, sharing memory with no copies.

### Mathematics

Code reads like the formula and runs at the speed of hand-tuned C.

```kotlin dovy
fun dot(a: List<f32>, b: List<f32>): f32 {
    var acc = Simd<f32, auto>.zero
    for (x, y) in a.lanes(acc).zip(b.lanes(acc)) { acc = x.fma(y, acc) }
    acc.sum()
}
```

- Operator overloading, `@` for matrix products, `**`, and multi-dimensional slicing such as `m[.., j]`.
- Plain loops over numbers are auto-vectorized; portable `Simd<T, N>` is stable from the first release and runs on x64, arm64 and WebAssembly.
- `BigInt`, `Decimal`, `Rational`, `Complex`, flat value types with no boxing, and BLAS and LAPACK under `Tensor`.

### The web

A service is declared in a few lines ([a taste](#a-taste)), and the runtime under it is built to sit at the top of the web benchmarks.

- Millions of lightweight fibers with blocking-style code.
- `io_uring`, `kqueue` and IOCP, with zero-copy request parsing and responses.
- Routes, JSON and SQL compiled at build time, with no reflection.
- Startup under 10 ms, and memory measured in megabytes, not gigabytes.

### Your existing code

The best language is worth little if moving to it means a rewrite. `dovy migrate` has the language model of your choice translate whole projects from **Java, Python, PHP and Rust**, guided by a porting kit that ships with the compiler, then runs the projects' own test suites and differential runs against the result, and keeps only what passes. Each source gains something different: memory, startup and the end of collector pauses from Java; 10x to 100x speed on CPU-bound Python code; speed and types from PHP; and from Rust, the same performance in code that is shorter, builds faster and is easier for a whole team to change ([chapter 16](spec/16-migration.md)).

## Measured: the same programs in eight languages

Ten programs, each written the same way in Dovy, C, Rust, Go, Java, JavaScript, PHP and Python, cover numeric loops (n-body, spectral norm), allocation (binary trees), vectors (a dot product, scalar and `Simd`), hash maps, sorting records and numbers with lambdas, dynamic dispatch through traits, `map`/`filter`/`fold` pipelines, and fibers passing messages over channels. Every program must print the same results as Dovy's, or the run fails. This run used the toolchains installed on its machine, which are not all the latest releases: **clang 18.1.3, rustc 1.97.0, Go 1.24.7, OpenJDK 21.0.13, Node.js 22.23.5, PHP 8.3.6 and CPython 3.13.18** (the run of 9 December, on the latest release of each, is kept in [`bench/results`](bench/results)). Time is wall time, start-up included, best of five runs after a warm-up, on a shared 4-core Linux x86-64 cloud machine (10 December 2026, Dovy's Phase 2 compiler). Everything is generated by [`bench/compare.py`](bench/compare.py) and published unedited, losses included; the full report is in [`bench/results/`](bench/results/2026-12-09-languages-linux-x64.md).

**Interactive charts, with every number on hover: [dovy.cc](https://dovy.cc/#benchmarks).** GitHub draws the two charts below itself:

```mermaid
xychart-beta horizontal
    title "Speed, Dovy = 100 (higher is faster; geometric mean of all programs)"
    x-axis ["Dovy", "Rust (rustc 1.97.0)", "C (clang 18.1.3)", "Go (go 1.24.7)", "Java (OpenJDK 21.0.13.1)", "JavaScript (Node.js 22.23.5)", "PHP (PHP 8.3.6)", "Python (CPython 3.13.18)"]
    y-axis "Speed" 0 --> 110
    bar [100, 74, 72, 52, 36, 24, 6, 3]
```

```mermaid
xychart-beta horizontal
    title "Peak memory, Dovy = 1 (lower is better; geometric mean of all programs)"
    x-axis ["Dovy", "C (clang 18.1.3)", "Rust (rustc 1.97.0)", "Go (go 1.24.7)", "Python (CPython 3.13.18)", "PHP (PHP 8.3.6)", "JavaScript (Node.js 22.23.5)", "Java (OpenJDK 21.0.13.1)"]
    y-axis "Memory relative to Dovy" 0 --> 10
    bar [1.0, 1.0, 1.0, 1.2, 4.1, 6.1, 7.4, 8.4]
```

<p align="center"><img alt="Time relative to Dovy per program, for C, Rust, Go and Java" src="assets/bench/speed-by-benchmark.svg" width="760"></p>

**Today Dovy is ahead of Rust and C on average** (Rust takes 1.35x Dovy's time, C 1.39x), **ahead of Go, Java, JavaScript, PHP and Python** (1.9x to 36x), and uses the least memory of the eight with C and Rust (2 MiB where Java and Node.js take 40 to 500 MiB). Dovy wins channels against C, Rust and Java by 4x to 5x, sorting against all seven (4.8x faster than C's `qsort`, 1.2x faster than Rust's standard sort), binary trees against C, Rust and Go by 1.3x to 2.4x, and dispatch through traits against C by 7% and Rust by 20%. Since the run of 9 December: sorting a million records and a million numbers went from 0.76x of Rust to 1.20x (radix digits chosen from the keys); binary trees from 0.86x of C to 1.33x and from 0.42x of Java to 0.77x (a class's fields of one exact class are destroyed in place, and small blocks are taken from and returned to the worker's pool by a few inline instructions, with the size class known at compile time); spectral norm from 0.83x of C to 0.99x (overflow checks on sums of indices are proven away); n-body from 0.84x of C to 1.01x; dispatch from 0.90x of C and 0.98x of Rust to 1.07x and 1.20x, with trait calls of few implementations made direct, the inline allocation, and the end of `main` leaving its memory to the operating system instead of freeing a million shapes one by one. Dovy still loses n-body to Rust by 10% (Rust's newer LLVM unrolls the five bodies it holds inline; Dovy equals C with the same LLVM), pipelines to C and Rust by 7 to 18% (C deletes the five rounds whose results are all odd, which Dovy must still scan for overflow) and the checked `Int` sum to C (the exact overflow check costs two more vector operations per vector), and binary trees to Java (its generational collector); hash maps, the dot product and the `Simd` dot product are within 5% of C. The runs are on different machines and toolchain versions, so they compare by ratios, not seconds. The charts are regenerated as those gaps close.

<details><summary>The numbers as tables (time, then peak memory in MiB)</summary>

| Benchmark | Dovy | C (clang 18.1.3) | Rust (rustc 1.97.0) | Go (go 1.24.7) | Java (OpenJDK 21.0.13.1) | JavaScript (Node.js 22.23.5) | PHP (PHP 8.3.6) | Python (CPython 3.13.18) |
|---|---|---|---|---|---|---|---|---|
| nbody (5000000) | 0.264 s (1.00x) | 0.265 s (1.01x) | 0.237 s (0.90x) | 0.449 s (1.70x) | 0.383 s (1.45x) | 0.468 s (1.77x) | 11.941 s (45.23x) | 20.710 s (78.44x) |
| spectral-norm (3000) | 0.483 s (1.00x) | 0.477 s (0.99x) | 0.497 s (1.03x) | 0.504 s (1.04x) | 0.641 s (1.33x) | 0.882 s (1.83x) | 16.927 s (35.07x) | 58.433 s (121.05x) |
| binary-trees (18) | 0.951 s (1.00x) | 1.266 s (1.33x) | 1.575 s (1.66x) | 2.261 s (2.38x) | 0.731 s (0.77x) | 1.282 s (1.35x) | 12.130 s (12.76x) | 26.947 s (28.34x) |
| dot (2000000) | 0.294 s (1.00x) | 0.287 s (0.98x) | 0.288 s (0.98x) | 0.305 s (1.04x) | 0.535 s (1.82x) | 0.471 s (1.60x) | 5.424 s (18.43x) | 13.858 s (47.09x) |
| simd-dot (2000000) | 0.120 s (1.00x) | 0.114 s (0.95x) | 0.280 s (2.32x) | 0.281 s (2.33x) | 0.482 s (4.00x) | 1.898 s (15.75x) | 5.147 s (42.73x) | 29.646 s (246.13x) |
| hashmap (2000000) | 0.130 s (1.00x) | 0.136 s (1.05x) | 0.124 s (0.96x) | 0.190 s (1.47x) | 0.329 s (2.54x) | 0.356 s (2.75x) | 0.202 s (1.56x) | 0.821 s (6.33x) |
| sort (1000000) | 0.072 s (1.00x) | 0.343 s (4.77x) | 0.087 s (1.20x) | 0.518 s (7.19x) | 0.763 s (10.60x) | 1.080 s (15.01x) | 2.146 s (29.81x) | 1.604 s (22.28x) |
| dispatch (1000000) | 0.114 s (1.00x) | 0.123 s (1.07x) | 0.137 s (1.20x) | 0.239 s (2.09x) | 0.266 s (2.33x) | 0.426 s (3.73x) | 1.559 s (13.64x) | 1.057 s (9.25x) |
| pipeline (1000000) | 0.041 s (1.00x) | 0.034 s (0.82x) | 0.038 s (0.93x) | 0.128 s (3.11x) | 0.332 s (8.09x) | 0.568 s (13.83x) | 1.112 s (27.08x) | 1.260 s (30.69x) |
| channels (200000) | 0.053 s (1.00x) | 0.269 s (5.05x) | 0.235 s (4.41x) | 0.050 s (0.94x) | 0.283 s (5.33x) | 0.380 s (7.15x) | 0.155 s (2.91x) | 1.663 s (31.27x) |
| **Geometric mean, time relative to Dovy** | **1.00x** | **1.39x** | **1.35x** | **1.91x** | **2.79x** | **4.19x** | **15.49x** | **36.24x** |

A figure above 1.00x means that language took longer than Dovy.

Programs measured against C only:

| Benchmark | Dovy | C (clang 18.1.3) |
|---|---|---|
| simd-clamp (2000000) | 0.101 s | 0.128 s (1.27x) |
| saxpy (2000000) | 0.125 s | 0.123 s (0.99x) |
| int-sum (2000000) | 0.307 s | 0.261 s (0.85x) |

Peak memory (MiB):

| Benchmark | Dovy | C | Rust | Go | Java | JavaScript | PHP | Python |
|---|---|---|---|---|---|---|---|---|
| nbody | 1.8 | 1.9 | 2.2 | 1.7 | 41.6 | 41.9 | 30.8 | 11.0 |
| spectral-norm | 1.8 | 2.1 | 2.2 | 1.7 | 40.7 | 42.1 | 31.0 | 11.2 |
| binary-trees | 33.7 | 34.0 | 34.2 | 42.1 | 497.8 | 262.1 | 123.5 | 58.8 |
| dot | 32.3 | 32.6 | 32.4 | 32.8 | 71.1 | 72.4 | 94.6 | 163.7 |
| simd-dot | 17.1 | 17.3 | 17.2 | 17.5 | 55.8 | 57.5 | 94.7 | 102.7 |
| hashmap | 37.8 | 53.7 | 27.6 | 25.7 | 159.9 | 97.3 | 69.2 | 92.0 |
| sort | 55.2 | 39.8 | 55.5 | 68.0 | 160.1 | 215.2 | 219.5 | 197.0 |
| dispatch | 47.7 | 40.2 | 47.8 | 52.2 | 80.6 | 159.8 | 126.5 | 105.2 |
| pipeline | 9.4 | 9.7 | 9.5 | 64.8 | 395.9 | 170.5 | 117.2 | 49.3 |
| channels | 1.6 | 2.2 | 2.3 | 1.6 | 66.1 | 45.1 | 30.9 | 11.8 |

</details>

## Performance targets

> 🎯 These are the gates every release must pass from Phase 2, when the benchmark suite runs on every change and its results are published with the losses ([chapter 27](spec/27-performance.md)).

| Metric | Target |
|---|---|
| Scalar code, release build | Within 1.1x of the fastest C, C++ or Rust code |
| Numeric loops and SIMD | Parity with C, C++ and Rust |
| GPU matrix products and convolutions | At least 95% of the vendor libraries |
| Training and inference | At least as fast as the leading frameworks |
| Web throughput | Within 10% of the fastest frameworks; at least 3x virtual-machine and interpreted stacks |
| Startup of a web service | Under 10 ms |
| Memory against virtual-machine stacks | 2x to 5x lower |
| Incremental dev rebuild | Under 1 second |

## What is in the language

- ✅ **Values and classes.** `value` types are stored inline and copied; `class` types have identity. Value types give flat, cache-friendly memory with no object headers.
- ✅ **Null safety and errors as values.** `T?`, `?.`, `??` and narrowing; `Result` with postfix `?`. No exceptions.
- 🔄 **Traits** that cover interfaces and abstract classes in one construct, with optional state and built-in delegation. Static and dynamic dispatch work; delegation is coming.
- ✅ **Enums with data and exhaustive `match`.**
- ✅ **Lambdas, closures and fibers**, with `async`/`await`, channels, `select`, timeouts and `shared class`.
- 🎯 **Data classes without boilerplate.** No getters and setters; `@Data`, `@Builder`, `@Key`, `@Hidden` and generated equality, hashing, printing and copying.
- 🎯 **Operator overloading** through a fixed set of traits, `@` for matrix products and multi-dimensional slicing, for mathematics and AI.
- 🎯 **Native AI and numerics.** Portable `Simd<T, N>` vectors from the first release; `Tensor` on CPU and GPU with fusion; `@Kernel` functions compiled for CUDA, ROCm, Metal, Vulkan and WebGPU; `@Differentiable` for gradients; direct bindings to cuBLAS, cuDNN, Metal Performance Shaders and the other vendor libraries.
- 🎯 **Compile-time code** instead of runtime reflection or macros: annotations, compile-time reflection and `@Derive`.
- 🎯 **Interoperability** with C, C++, Rust, Python and Java libraries, with the C ABI as the hub.
- 🎯 **Migration** from Java first, then Python, then PHP and Rust.
- 🔄 **Single or modular builds.** One static executable by default (✅); any dependency can instead be a dynamic library, loaded at startup or lazily on first call, changed with one line in `dovy.toml`; plugins with stable, versioned interfaces ([23.9](spec/23-targets-and-execution.md#239-libraries-dynamic-linking-and-plugins)).
- 🔄 **Collections and streams.** `List`, `Map` and `Set` work today; persistent and concurrent variants, pipelines fused into single loops, and one `Seq` type for lazy, asynchronous, parallel, push-based and I/O streams with backpressure are coming ([chapter 28](spec/28-collections-and-streams.md)).
- 🎯 **Dependencies from GitHub**, by URL and version tag, locked by commit and checksum, with vendoring and offline builds; C, C++, Python, Java, Rust and npm libraries fetched from their own ecosystems through the same `dovy.toml` ([chapter 12](spec/12-modules-and-packages.md#124-dependencies-versions-and-resolution)).
- 🎯 **One program, many machines.** Fibers, channels, supervision and structured concurrency extend across a cluster: remote tasks and objects, channels with backpressure over the network, only checked data crossing machines, failure in the types, rolling upgrades proved compatible before deployment, and whole clusters simulated deterministically in tests ([chapter 29](spec/29-distributed-execution.md)).
- 🔄 **One tool**, `dovy`: build, run, check and debug work today; test, format, lint, document, profile, manage packages and migrate are coming.

## Implementation status

Estimates are calibrated on the measured pace: Phases 0 and 1 took about 30 hours of work. Details, risks and the full implementation checklist are in [the roadmap](spec/roadmap.md#implementation-status).

| Phase | Estimate | Done | Ends with |
|---|---|---|---|
| 0. Foundation | Done | ✅ 100% | Native "hello world" on macOS, Linux and Windows |
| 1. Core language | Done | ✅ 100% | The whole language compiles and runs natively, with a debugger |
| 2. Services | 3 to 5 days | 🔄 87% | A real web service in one binary at its performance targets, with release builds, SIMD and conveniences |
| 3. Tools and plugins | 1 to 2 days | 🔄 97% | The language server and the IDE plugins for Android Studio, IntelliJ IDEA and VS Code |
| 4. Database proof of concept: Dovy-DB | 2 to 3 weeks | 🔄 64% | A multi-model transactional database written in Dovy, with row and column tables, isolation levels, row and table locks and deadlock detection, on one node and on a cluster |
| 5. AI proof of concept: Dovy-AI | 2 to 4 weeks | 🔄 4% | Dovy's own deep-learning stack, with native tensors, CUDA and Metal kernels and compiled autodiff, benchmarked against PyTorch |
| 6. Migration demo | 4 to 7 days | ⬜ 0% | A real Java service migrated, tests passing, benchmarks published |
| 7. Usable 0.x | 2 to 4 weeks | ⬜ 0% | WebAssembly, embedded targets, package registry, Rust and JavaScript interop, stable APIs, outside users |
| 8. User interfaces: Dovy-UI | 3 to 5 weeks | ⬜ 0% | One UI toolkit drawing the same responsive interface on macOS, Windows, Linux, iOS, Android and the web ([chapter 30](spec/30-user-interfaces.md)) |
| 9. Stable release: every platform | 2 to 4 weeks | ⬜ 0% | Every GPU backend, distributed pipelines and training, migration from PHP and Rust, full conformance suite, long-term support |
| **Total to 1.0, code complete** | **about 4 to 5 months** | **about 35%** | Outside users and an outside security review set the final date |

Phase 1 so far: the type checker, the Cranelift backend and `dovy run`; debug information and a debug adapter on every OS; enums, `match`, nullable types, `Result`, generics and traits; reference counting, strings, lists, maps, sets, weak references and a cycle collector; the runtime, with fibers on a multi-threaded scheduler, `async`/`await` with cancellation and timeouts, channels and `select`, `shared class`, failures that unwind, and console input; lambdas and closures. Percentages are weighted by each phase's estimated effort, and work counts only once it is on `main` with its tests passing.

## The specification

Start with [SPEC.md](SPEC.md). It links to:

- [Design foundations](spec/design-foundations.md): the 42 decisions that shape everything else, with the alternatives considered
- [A tour of Dovy](spec/00-tour.md): the language in fifteen minutes
- The language chapters, 1 to 14, and [distributed execution](spec/29-distributed-execution.md)
- The ecosystem chapters: interoperability, migration, standard library, tooling, testing, debugging and [built-in conveniences](spec/24-conveniences.md)
- [Semantic rules and conformance](spec/25-semantics.md), [versions, evolution and governance](spec/26-evolution.md) and [performance goals and benchmark gates](spec/27-performance.md)
- [Getting started](docs/01-getting-started.md): build the tool, then create, build, run, check and debug a program today
- [Memory without a garbage collector](docs/02-memory-model.md): reference counting, moves, `inout`, cycles and arenas, compared with ownership and borrowing
- [Building by module](docs/03-building-by-module.md): the language, the database, the UI and the AI framework build separately, so you build only what you use
- [First projects](docs/first-projects/README.md): designs for a sharded multi-model database and the genta AI rewrite, the Dovy features each needs, and the gaps they found in the specification
- [The roadmap](spec/roadmap.md) and [the decision log](spec/decisions.md)

## Migration service

Besides running `dovy migrate` locally, projects can be migrated through a hosted website, or through the same service installed inside a company's own network. Both run the same open-source tool. Details are in [chapter 16](spec/16-migration.md#1611-the-migration-service).

## Contributing

Issues and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to build and test, and the terms of contributions. The [decision log](spec/decisions.md) records why the language is the way it is.

## Support

If Dovy is useful to you, you can support its development at [buymeacoffee.com/mknassim](https://buymeacoffee.com/mknassim).

## Licence

<img align="left" hspace="24" alt="Dovy app icon" src="assets/logo/dovy-app-icon-gradient-512.png" width="120">

Copyright (c) 2026 Nassim MOUALEK.

| What | Licence | In short |
|---|---|---|
| Compiler, runtime, standard library, tools (`crates/`, `tests/`) | MIT or Apache 2.0, at your option | Use it for anything, commercial products included |
| Specification and documentation (`SPEC.md`, `spec/`, `docs/`) | CC BY-NC-SA 4.0 | Read, share, translate and adapt freely for non-commercial use; a paid book, course or training built on them needs a commercial licence |
| Programs you write in Dovy | Yours | Your source code is yours, under any licence you choose. A compiled program contains Dovy's runtime and standard library, so distributing it means including Dovy's licence notice; `dovy build` writes that file for you |

**A - The Dovy compiler, runtime, standard library and tools are licensed under:**

- The MIT License ([LICENSE-MIT](LICENSE-MIT)), or
- The Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option. The copyright and licence notices, and the [NOTICE](NOTICE) file for the Apache licence, must be kept as those licences require.

**Distributing a program built with Dovy.** Every compiled Dovy program contains parts of the runtime and standard library. Whoever distributes the program, as a binary, a container image, an installer or embedded in a device, must include Dovy's copyright notice and licence text with it, as the MIT and Apache licences require. There is no runtime exception. `dovy build` writes a `THIRD-PARTY-NOTICES.txt` next to the program with Dovy's notice and those of every dependency built into it, and `dovy licences` prints it, so complying means shipping that file. A program that only runs on your own servers is not distributed, and needs nothing.

**B - The specification and documentation** ([SPEC.md](SPEC.md), [`spec/`](spec/), and `docs/` when it exists) are licensed under [CC BY-NC-SA 4.0](LICENSE-DOCS): free to read, share, translate and adapt for non-commercial use. A paid book, course, training or certification that reproduces or adapts them needs a [commercial licence](COMMERCIAL-LICENSE.md) (10% royalty). Writing your own original material about Dovy needs no licence.

Contributions are accepted on the terms in [CONTRIBUTING.md](CONTRIBUTING.md#licence-of-contributions).

Dovy™ and the Dovy logo are trademarks of Nassim MOUALEK. The licences above do not grant rights to them; see [TRADEMARKS.md](TRADEMARKS.md).
