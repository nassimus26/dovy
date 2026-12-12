<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/dovy-logo-dark.svg">
    <img alt="Dovy" src="assets/logo/dovy-logo-light.svg" width="440">
  </picture>
</p>

# Dovy

**Write it like Python or Kotlin. Run it faster than C. Ship it as one file.**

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

> Throughout this page, ✅ means it works today, 🔄 that it is being finished, and 🎯 that it is planned. Measured results are in [Measured](#measured-the-same-programs-in-eight-languages); the [performance targets](#performance-targets) are the bar every release must meet.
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

## A complete service

> 🔄 The built-in conveniences of [chapter 24](spec/24-conveniences.md) compile today: validation, JSON, configuration, controllers, repositories with SQL checked at build time, injection, events, schedules, logs and metrics, each tested in [`tests/conformance/run`](tests/conformance/run). This exact file also needs the last pieces of Phase 2, such as row mapping with `@Derive(Row)` and a database that controllers share across threads. The [tutorials](tutorials/README.md) and the [website](https://dovy.cc/) show services that run today.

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

- **Compiler** ✅, in Rust, under [`crates/`](crates/): a lossless parser (`dovy_syntax`), name resolution and a bidirectional type checker with exhaustiveness and shareability checks (`dovy_hir`), a mid-level IR where reference counting is inserted and then optimized away (`dovy_mir`), and native code through Cranelift (`dovy_codegen_cranelift`). 🎯 LLVM for release builds and WebAssembly from Phase 2, and MLIR for tensors and GPU kernels from Phase 7, all three behind one backend interface ([21.8](spec/21-implementation.md#218-three-backends-one-behaviour)).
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

A service is declared in a few lines ([a complete service](#a-complete-service)), and the runtime under it is built to sit at the top of the web benchmarks.

- Millions of lightweight fibers with blocking-style code.
- `io_uring`, `kqueue` and IOCP, with zero-copy request parsing and responses.
- Routes, JSON and SQL compiled at build time, with no reflection.
- Startup under 10 ms, and memory measured in megabytes, not gigabytes.

### Your existing code

The best language is worth little if moving to it means a rewrite. `dovy migrate` has the language model of your choice translate whole projects from **Java, Python, PHP and Rust**, guided by a porting kit that ships with the compiler, then runs the projects' own test suites and differential runs against the result, and keeps only what passes. Each source gains something different: memory, startup and the end of collector pauses from Java; 10x to 100x speed on CPU-bound Python code; speed and types from PHP; and from Rust, the same performance in code that is shorter, builds faster and is easier for a whole team to change ([chapter 16](spec/16-migration.md)).

## Measured: the same programs in nine languages

Twenty-one programs, each written the same way in Dovy, C, Rust, Go, Java, C#, JavaScript, PHP and Python, are in two groups. Three are whole small programs: an interpreter (a script cut into tokens, parsed into a tree and run), a ray tracer (spheres, a light, shadows and mirrors) and a log report (a web server's log split, summed per route in a map and sorted for its percentiles). Eighteen are kernels that take one thing at a time: numeric loops (n-body, spectral norm), allocation (binary trees), vectors (a dot product, scalar and `Simd`, and a dot product of quantized bytes), hash maps, strings (a text built, split into words, counted in a map and upper-cased), regular expressions (every match of three patterns in a long text; C with the POSIX expressions of its library, and no Rust program, whose standard library has none), permutations (fannkuch), sorting records and numbers with lambdas, dynamic dispatch through traits, `map`/`filter`/`fold` pipelines, fibers passing messages over channels, and a text grown piece by piece. The tables give a mean for each group and one for all, and how long each program takes to build. Every program must print the same results as Dovy's, or the run fails. This run used the toolchains installed on its machine, which are not all the latest releases: **clang 18.1.3, rustc 1.97.0, Go 1.24.7, OpenJDK 21.0.13, .NET 10.0.116, Node.js 22.23.5, PHP 8.3.6 and CPython 3.13.18** (the run of 9 December, on the latest release of each, is kept in [`bench/results`](bench/results)). Time is wall time, start-up included, best of five runs after a warm-up, on a shared 4-core Linux x86-64 cloud machine (12 December 2026, Dovy's Phase 2 compiler). Everything is generated by [`bench/compare.py`](bench/compare.py) and published unedited, losses included; the full report is in [`bench/results/`](bench/results/2026-12-09-languages-linux-x64.md).

**Interactive charts, with every number on hover: [dovy.cc](https://dovy.cc/#benchmarks).** GitHub draws the two charts below itself:

```mermaid
xychart-beta horizontal
    title "Speed, Dovy = 100 (higher is faster; geometric mean of all programs)"
    x-axis ["Dovy", "C (clang 18.1.3)", "Rust (rustc 1.97.0)", "Go (go 1.24.7)", "C# (.NET 10.0.116)", "Java (OpenJDK 21.0.13.1)", "JavaScript (Node.js 22.23.5)", "PHP (PHP 8.3.6)", "Python (CPython 3.13.18)"]
    y-axis "Speed" 0 --> 110
    bar [100, 85, 80, 54, 42, 36, 27, 8, 3]
```

```mermaid
xychart-beta horizontal
    title "Peak memory, Dovy = 1 (lower is better; geometric mean of all programs)"
    x-axis ["C (clang 18.1.3)", "Dovy", "Rust (rustc 1.97.0)", "Go (go 1.24.7)", "Python (CPython 3.13.18)", "C# (.NET 10.0.116)", "PHP (PHP 8.3.6)", "JavaScript (Node.js 22.23.5)", "Java (OpenJDK 21.0.13.1)"]
    y-axis "Memory relative to Dovy" 0 --> 11
    bar [0.9, 1.0, 1.0, 1.2, 3.8, 5.7, 6.2, 8.5, 9.7]
```

<p align="center"><img alt="Time relative to Dovy per program, for C, Rust, Go, Java, C# and Python" src="assets/bench/speed-by-benchmark.svg" width="760"></p>

**Today Dovy is ahead of Rust and C on average** (Rust takes 1.24x Dovy's time, C 1.18x), **ahead of Go, C#, Java, JavaScript, PHP and Python** (1.87x to 29x), and uses the least memory of the nine with C and Rust. **On the three whole programs alone Dovy is level with C and Rust** (C 0.97x, Rust 0.99x: it wins the interpreter and the ray tracer and loses the log report, 0.80x of C, where splitting each line into strings costs more than C's pointers into the text), ahead of Go (1.36x), Java (2.37x) and C# (2.56x). **Dovy's build is not the fastest**: a small program builds in about a quarter of a second, against a tenth for C and 0.15 s for Go (Rust 0.66x of Dovy's time, Java 1.29x, C# 4.1x), and a program that uses a regular expression or `split` takes 2 s, which is the next thing to fix. **These build times are those of today's compiler, which is written in Rust; the compiler written in Dovy itself, planned for the self-hosting step, is meant to build faster than this one.** **A build and an interpreter's start are not the same thing and should not be compared**: JavaScript, PHP and Python have no build, so their column is the time from launch to the output at the smallest size, with no cache. The paragraphs below were written for the run of 11 December, of the eighteen kernels in eight languages; their ratios moved by a few points in this run. Then, Dovy used the least memory of the eight with C and Rust (2 MiB where Java and Node.js take 40 to 500 MiB). The averages are lower than in the run before because of one of the two programs added in this run, the string program `words`, which Dovy still loses to C, is level with Go on and wins against Rust: it takes 1.25x C's time, 0.81x Rust's and 0.90x Go's, with the memory of Rust (it was 5.8x C's time before this run's work on strings: ASCII case mapping without the Unicode tables, plain reference counts while the program has one thread, a `map`/`filter` chain over strings counted in one loop with no list built, values moved into lists and lent to calls without being counted, a map that replaces a value beside its key without touching the key, and a string freed at its last release without a place in the destruction work list; a string per word still costs an allocation in `split` and one in `upper()`). The other, fannkuch, Dovy wins against all seven (1.3x faster than C and Rust). Two more programs were added after that, each for a weakness a probe had shown and the compiler then lost: `matmul`, the product of two matrices kept in flat lists, was 3x slower than C until indices such as `c[i * n + j]` were proven in range once before the inner loop, which now vectorizes, and Dovy wins it against all seven (C by 10%, Rust by 4%); `format`, which builds a line of text from two numbers, splits it and reads a number back, was 2.2x slower than C's `snprintf` and `strtoll` until integers were formatted directly and an interpolation became one allocation, and, after the runtime's handling of short strings was trimmed (copies by words, a string freed at its last release without a count change, a list of strings released on the spot), and then a returned list and the numbers of an interpolation stopped being counted, is now level with C or a little ahead (C takes 1.17x Dovy's time in the last run, with the host's noise) and ahead of the other six. A sixteenth, `stencil`, came from a third probe: a grid kept as a list of rows could be read only by counting each row up and down at every cell (20 times C's time) and could not be written through two indices at all. `grid[i][j] = v` now changes the row where it is, a row is read without being counted, and an inner loop finds its rows once before it starts; Dovy is within 5% of C on it and takes half the time of Rust and Go. A seventeenth, `regex`, finds every match of three regular expressions in a long text. A probe had shown Dovy's search at 5 times Python's time; a search now reads the text once through an automaton built as it goes, to find where a match may be, and decides each such stretch by steps. Dovy wins it against C's POSIX expressions (2.1x), Go (8x), Java (3.5x), Python (3.3x) and JavaScript (1.7x), and loses it to PHP, whose PCRE compiles a pattern to machine code (PHP takes 0.77x Dovy's time). Dovy wins channels against C, Rust and Java by 5x to 7x, sorting against all seven (4.1x faster than C's `qsort`, 1.2x faster than Rust's standard sort), binary trees against C, Rust and Go by 1.3x to 1.9x, dispatch through traits against C by 4% and Rust by 19%, and the dot product of quantized bytes against C and Rust by 10% and 12% (`dotAccumulate` is computed with the processor's multiply-and-add instructions, one `vpdpbusd` or `sdot` where it has them, and still fails on overflow). Since the run of 9 December: sorting a million records and a million numbers went from 0.76x of Rust to 1.24x (radix digits chosen from the keys); binary trees from 0.86x of C to 1.36x and from 0.42x of Java to 0.79x (a class's fields of one exact class are destroyed in place, and small blocks are taken from and returned to the worker's pool by a few inline instructions, with the size class known at compile time); spectral norm from 0.83x of C to 0.99x (overflow checks on sums of indices are proven away); n-body from 0.84x of C to 1.02x; dispatch from 0.90x of C and 0.98x of Rust to 1.07x and 1.23x, with trait calls of few implementations made direct, the inline allocation, and the end of `main` leaving its memory to the operating system instead of freeing a million shapes one by one; pipelines from 0.82x of C and 0.93x of Rust to 0.93x and 1.08x, because the compiler now knows the range of the numbers a function puts in its own list and drops the overflow checks that range makes impossible. Dovy still loses n-body to Rust by 20% (Rust's newer LLVM unrolls the five bodies it holds inline; Dovy equals C with the same LLVM, and storing the bodies inline as values changes nothing) and the checked `Int` sum to C's unchecked sum by 17% in this run and 28% in the one before, with the same machine code (the exact overflow check costs two more vector operations per vector; against C with the same checks Dovy is 1.2x to 2x faster), and binary trees to Java (its generational collector); the hash map of integers is 15% behind C in this run and level with it in the one before, and the dot product and the `Simd` dot product are within 7% of C. The tables give the best of five runs; the medians and the spread of the runs, which take turns between the languages, are in the full report. The runs are on different machines and toolchain versions, so they compare by ratios, not seconds. The charts are regenerated as those gaps close.

<details><summary>The numbers as tables (time, then peak memory in MiB)</summary>

| Benchmark | Dovy | C (clang 18.1.3) | Rust (rustc 1.97.0) | Go (go 1.24.7) | Java (OpenJDK 21.0.13.1) | C# (.NET 10.0.116) | JavaScript (Node.js 22.23.5) | PHP (PHP 8.3.6) | Python (CPython 3.13.18) |
|---|---|---|---|---|---|---|---|---|---|
| nbody (5000000) | 0.247 s (1.00x) | 0.228 s (0.92x) | 0.170 s (0.69x) | 0.371 s (1.50x) | 0.360 s (1.46x) | 0.457 s (1.85x) | 0.400 s (1.62x) | 10.358 s (41.97x) | 17.859 s (72.36x) |
| spectral-norm (3000) | 0.451 s (1.00x) | 0.454 s (1.01x) | 0.409 s (0.91x) | 0.456 s (1.01x) | 0.499 s (1.11x) | 0.488 s (1.08x) | 0.793 s (1.76x) | 14.652 s (32.46x) | 46.607 s (103.26x) |
| binary-trees (18) | 1.046 s (1.00x) | 1.242 s (1.19x) | 1.525 s (1.46x) | 2.246 s (2.15x) | 0.808 s (0.77x) | 1.306 s (1.25x) | 1.427 s (1.36x) | 10.851 s (10.37x) | 30.344 s (29.00x) |
| dot (2000000) | 0.297 s (1.00x) | 0.282 s (0.95x) | 0.309 s (1.04x) | 0.300 s (1.01x) | 0.536 s (1.81x) | 0.378 s (1.28x) | 0.564 s (1.90x) | 5.510 s (18.58x) | 13.178 s (44.44x) |
| simd-dot (2000000) | 0.143 s (1.00x) | 0.134 s (0.93x) | 0.276 s (1.92x) | 0.308 s (2.15x) | 0.451 s (3.15x) | 0.330 s (2.30x) | 1.733 s (12.10x) | 5.333 s (37.23x) | 27.840 s (194.35x) |
| quantized-dot (200000) | 0.043 s (1.00x) | 0.042 s (0.97x) | 0.045 s (1.03x) | 0.088 s (2.02x) | 0.142 s (3.26x) | 0.121 s (2.80x) | 0.185 s (4.26x) | 2.701 s (62.24x) | 11.971 s (275.80x) |
| hashmap (2000000) | 0.153 s (1.00x) | 0.149 s (0.97x) | 0.210 s (1.37x) | 0.288 s (1.88x) | 0.463 s (3.02x) | 0.274 s (1.79x) | 0.636 s (4.15x) | 0.368 s (2.40x) | 1.339 s (8.74x) |
| words (500000) | 0.050 s (1.00x) | 0.045 s (0.89x) | 0.070 s (1.39x) | 0.059 s (1.18x) | 0.214 s (4.25x) | 0.114 s (2.27x) | 0.279 s (5.54x) | 0.132 s (2.62x) | 0.264 s (5.25x) |
| regex (200000) | 0.103 s (1.00x) | 0.227 s (2.19x) |  | 0.800 s (7.73x) | 0.303 s (2.93x) | 0.246 s (2.38x) | 0.178 s (1.72x) | 0.092 s (0.89x) | 0.339 s (3.28x) |
| fannkuch (10) | 0.191 s (1.00x) | 0.225 s (1.18x) | 0.228 s (1.20x) | 0.190 s (1.00x) | 0.291 s (1.53x) | 0.239 s (1.26x) | 0.319 s (1.67x) | 2.261 s (11.87x) | 6.171 s (32.39x) |
| matmul (500) | 0.055 s (1.00x) | 0.043 s (0.78x) | 0.042 s (0.77x) | 0.070 s (1.28x) | 0.133 s (2.43x) | 0.152 s (2.78x) | 0.196 s (3.57x) | 2.758 s (50.32x) | 11.298 s (206.17x) |
| stencil (1500) | 0.056 s (1.00x) | 0.055 s (0.98x) | 0.099 s (1.78x) | 0.094 s (1.67x) | 0.212 s (3.79x) | 0.182 s (3.26x) | 0.205 s (3.66x) | 3.176 s (56.74x) | 5.298 s (94.64x) |
| format (1000000) | 0.062 s (1.00x) | 0.062 s (1.01x) | 0.084 s (1.36x) | 0.118 s (1.91x) | 0.241 s (3.89x) | 0.201 s (3.25x) | 0.188 s (3.05x) | 0.161 s (2.60x) | 0.287 s (4.64x) |
| append (2000000) | 0.092 s (1.00x) | 0.095 s (1.04x) | 0.127 s (1.39x) | 0.257 s (2.80x) | 0.185 s (2.02x) | 0.106 s (1.16x) | 0.411 s (4.49x) | 0.340 s (3.71x) | 0.534 s (5.83x) |
| sort (1000000) | 0.085 s (1.00x) | 0.289 s (3.38x) | 0.089 s (1.04x) | 0.579 s (6.78x) | 0.834 s (9.76x) | 0.502 s (5.87x) | 1.157 s (13.54x) | 2.582 s (30.22x) | 1.913 s (22.39x) |
| dispatch (1000000) | 0.103 s (1.00x) | 0.124 s (1.21x) | 0.132 s (1.29x) | 0.246 s (2.39x) | 0.266 s (2.59x) | 0.217 s (2.11x) | 0.469 s (4.57x) | 2.053 s (20.00x) | 1.056 s (10.29x) |
| pipeline (1000000) | 0.034 s (1.00x) | 0.033 s (0.96x) | 0.038 s (1.11x) | 0.139 s (4.07x) | 0.369 s (10.81x) | 0.269 s (7.87x) | 0.605 s (17.71x) | 0.966 s (28.30x) | 1.071 s (31.36x) |
| channels (200000) | 0.048 s (1.00x) | 0.264 s (5.48x) | 0.241 s (5.02x) | 0.049 s (1.03x) | 0.318 s (6.60x) | 0.264 s (5.50x) | 0.372 s (7.74x) | 0.144 s (3.00x) | 1.847 s (38.39x) |
| **Geometric mean of the kernels above** | **1.00x** | **1.22x** | **1.30x** | **1.97x** | **2.87x** | **2.34x** | **3.87x** | **12.52x** | **29.92x** |
| interpreter (30000) | 0.211 s (1.00x) | 0.227 s (1.07x) | 0.220 s (1.04x) | 0.199 s (0.94x) | 0.319 s (1.51x) | 0.324 s (1.53x) | 0.302 s (1.43x) | 2.826 s (13.39x) | 4.630 s (21.93x) |
| raytracer (500) | 0.073 s (1.00x) | 0.079 s (1.08x) | 0.081 s (1.10x) | 0.109 s (1.49x) | 0.333 s (4.54x) | 0.296 s (4.03x) | 0.289 s (3.94x) | 7.559 s (102.95x) | 12.552 s (170.96x) |
| logs (500000) | 0.321 s (1.00x) | 0.256 s (0.80x) | 0.269 s (0.84x) | 0.576 s (1.79x) | 0.626 s (1.95x) | 0.874 s (2.72x) | 1.212 s (3.78x) | 0.624 s (1.94x) | 1.172 s (3.65x) |
| **Geometric mean of the app-shaped programs above** | **1.00x** | **0.97x** | **0.99x** | **1.36x** | **2.37x** | **2.56x** | **2.77x** | **13.89x** | **23.92x** |
| **Geometric mean, time relative to Dovy** | **1.00x** | **1.18x** | **1.24x** | **1.87x** | **2.79x** | **2.37x** | **3.69x** | **12.71x** | **28.97x** |

A figure above 1.00x means that language took longer than Dovy.

Programs measured against C only:

| Benchmark | Dovy | C (clang 18.1.3) | C with overflow checks |
|---|---|---|---|
| simd-clamp (2000000) | 0.105 s | 0.147 s (1.40x) | |
| saxpy (2000000) | 0.139 s | 0.141 s (1.02x) | |
| int-sum (2000000) | 0.406 s | 0.339 s (0.84x) | 0.584 s (1.44x) |

Build time, best of two builds of the program's source alone (the toolchain's own libraries are already built; nothing of an earlier build of the program is reused). JavaScript, PHP and Python have no build: theirs is the time from launch to the output at the smallest size, with no cache:

| Benchmark | Dovy | C | Rust | Go | Java | C# | JavaScript | PHP | Python |
|---|---|---|---|---|---|---|---|---|---|
| nbody | 0.29 s | 0.10 s (0.35x) | 0.20 s (0.70x) | 0.16 s (0.57x) | 0.50 s (1.75x) | 1.60 s (5.57x) | 0.03 s (0.11x) | 0.02 s (0.08x) | 0.02 s (0.06x) |
| spectral-norm | 0.28 s | 0.10 s (0.35x) | 0.18 s (0.62x) | 0.14 s (0.51x) | 0.44 s (1.54x) | 1.54 s (5.44x) | 0.03 s (0.10x) | 0.04 s (0.14x) | 0.06 s (0.20x) |
| binary-trees | 0.24 s | 0.08 s (0.34x) | 0.16 s (0.66x) | 0.14 s (0.60x) | 0.49 s (2.07x) | 1.56 s (6.57x) | 0.03 s (0.12x) | 0.02 s (0.09x) | 0.01 s (0.06x) |
| dot | 0.22 s | 0.08 s (0.36x) | 0.17 s (0.76x) | 0.14 s (0.65x) | 0.44 s (2.00x) | 1.51 s (6.84x) | 0.03 s (0.13x) | 0.03 s (0.12x) | 0.02 s (0.09x) |
| simd-dot | 0.24 s | 0.09 s (0.36x) | 0.17 s (0.72x) | 0.15 s (0.62x) | 0.42 s (1.78x) | 1.48 s (6.28x) | 0.03 s (0.12x) | 0.02 s (0.10x) | 0.03 s (0.11x) |
| quantized-dot | 0.28 s | 0.07 s (0.25x) | 0.17 s (0.61x) | 0.14 s (0.50x) | 0.38 s (1.35x) | 1.53 s (5.38x) | 0.03 s (0.10x) | 0.04 s (0.12x) | 0.06 s (0.21x) |
| hashmap | 0.33 s | 0.09 s (0.26x) | 0.25 s (0.77x) | 0.14 s (0.45x) | 0.49 s (1.50x) | 1.51 s (4.65x) | 0.03 s (0.10x) | 0.02 s (0.07x) | 0.01 s (0.04x) |
| words | 0.64 s | 0.10 s (0.16x) | 0.35 s (0.55x) | 0.15 s (0.23x) | 0.50 s (0.78x) | 1.58 s (2.46x) | 0.03 s (0.05x) | 0.02 s (0.03x) | 0.01 s (0.02x) |
| regex | 2.02 s | 0.08 s (0.04x) |  | 0.16 s (0.08x) | 0.48 s (0.24x) | 1.55 s (0.77x) | 0.03 s (0.01x) | 0.02 s (0.01x) | 0.02 s (0.01x) |
| fannkuch | 0.26 s | 0.09 s (0.33x) | 0.17 s (0.65x) | 0.13 s (0.50x) | 0.47 s (1.80x) | 1.51 s (5.77x) | 0.03 s (0.11x) | 0.03 s (0.10x) | 0.02 s (0.07x) |
| matmul | 0.26 s | 0.08 s (0.32x) | 0.19 s (0.75x) | 0.14 s (0.55x) | 0.44 s (1.71x) | 1.54 s (6.04x) | 0.03 s (0.10x) | 0.02 s (0.08x) | 0.01 s (0.05x) |
| stencil | 0.30 s | 0.09 s (0.29x) | 0.21 s (0.70x) | 0.14 s (0.48x) | 0.44 s (1.47x) | 1.53 s (5.13x) | 0.03 s (0.08x) | 0.02 s (0.07x) | 0.01 s (0.05x) |
| format | 0.23 s | 0.07 s (0.30x) | 0.19 s (0.79x) | 0.14 s (0.58x) | 0.46 s (1.98x) | 1.51 s (6.45x) | 0.02 s (0.10x) | 0.02 s (0.09x) | 0.01 s (0.06x) |
| append | 0.23 s | 0.08 s (0.36x) | 0.16 s (0.71x) | 0.15 s (0.63x) | 0.46 s (1.99x) | 1.62 s (7.05x) | 0.02 s (0.10x) | 0.02 s (0.10x) | 0.01 s (0.06x) |
| sort | 0.77 s | 0.10 s (0.12x) | 0.35 s (0.46x) | 0.15 s (0.20x) | 0.54 s (0.70x) | 1.57 s (2.03x) | 0.03 s (0.03x) | 0.02 s (0.03x) | 0.02 s (0.02x) |
| dispatch | 0.26 s | 0.08 s (0.31x) | 0.17 s (0.64x) | 0.14 s (0.53x) | 0.50 s (1.93x) | 1.47 s (5.64x) | 0.03 s (0.11x) | 0.02 s (0.08x) | 0.01 s (0.05x) |
| pipeline | 0.24 s | 0.08 s (0.34x) | 0.16 s (0.67x) | 0.16 s (0.66x) | 0.53 s (2.22x) | 1.50 s (6.27x) | 0.03 s (0.11x) | 0.02 s (0.10x) | 0.02 s (0.07x) |
| channels | 0.33 s | 0.09 s (0.28x) | 0.62 s (1.88x) | 0.14 s (0.44x) | 0.49 s (1.50x) | 1.50 s (4.56x) | 0.03 s (0.09x) | 0.02 s (0.07x) | 0.03 s (0.09x) |
| interpreter | 0.86 s | 0.14 s (0.16x) | 0.40 s (0.46x) | 0.16 s (0.19x) | 0.60 s (0.70x) | 1.59 s (1.85x) | 0.04 s (0.05x) | 0.03 s (0.04x) | 0.03 s (0.04x) |
| raytracer | 0.30 s | 0.12 s (0.40x) | 0.19 s (0.63x) | 0.15 s (0.50x) | 0.56 s (1.85x) | 1.54 s (5.10x) | 0.04 s (0.13x) | 0.07 s (0.23x) | 0.10 s (0.32x) |
| logs | 2.03 s | 0.12 s (0.06x) | 0.67 s (0.33x) | 0.15 s (0.07x) | 0.55 s (0.27x) | 1.65 s (0.82x) | 0.03 s (0.02x) | 0.02 s (0.01x) | 0.02 s (0.01x) |
| **Geometric mean, build time relative to Dovy** | **1.00x** | **0.24x** | **0.66x** | **0.39x** | **1.29x** | **4.12x** | **0.08x** | **0.07x** | **0.06x** |

Peak memory (MiB):

| Benchmark | Dovy | C | Rust | Go | Java | C# | JavaScript | PHP | Python |
|---|---|---|---|---|---|---|---|---|---|
| nbody | 1.8 | 1.9 | 2.2 | 1.8 | 40.7 | 25.8 | 42.0 | 30.8 | 11.0 |
| spectral-norm | 1.7 | 2.1 | 2.2 | 1.8 | 40.5 | 24.5 | 41.7 | 31.2 | 11.3 |
| binary-trees | 33.7 | 34.0 | 34.2 | 47.9 | 498.1 | 187.9 | 263.7 | 123.8 | 58.8 |
| dot | 32.4 | 32.6 | 32.4 | 32.8 | 70.7 | 55.6 | 72.3 | 94.6 | 163.7 |
| simd-dot | 17.1 | 17.3 | 17.2 | 17.3 | 55.5 | 40.4 | 57.3 | 94.5 | 102.8 |
| quantized-dot | 2.1 | 2.5 | 2.4 | 2.1 | 40.4 | 25.9 | 39.7 | 39.8 | 15.7 |
| hashmap | 37.8 | 53.7 | 27.6 | 25.7 | 157.5 | 84.9 | 96.8 | 69.4 | 92.0 |
| words | 31.8 | 27.3 | 31.0 | 20.6 | 98.2 | 85.9 | 156.7 | 62.5 | 54.7 |
| regex | 35.0 | 7.5 |  | 27.5 | 87.5 | 142.1 | 96.7 | 76.3 | 32.8 |
| fannkuch | 1.7 | 2.0 | 2.2 | 1.7 | 42.8 | 28.2 | 39.6 | 31.3 | 10.7 |
| matmul | 7.5 | 7.6 | 7.7 | 7.5 | 47.7 | 34.3 | 47.7 | 44.9 | 39.6 |
| stencil | 36.2 | 36.5 | 36.4 | 37.6 | 86.6 | 60.4 | 79.2 | 137.2 | 183.8 |
| format | 1.7 | 2.0 | 2.2 | 7.4 | 175.9 | 161.0 | 73.3 | 30.9 | 10.7 |
| append | 25.3 | 18.1 | 18.0 | 55.4 | 142.8 | 94.5 | 194.5 | 61.7 | 26.7 |
| sort | 55.2 | 39.8 | 55.3 | 82.4 | 158.4 | 111.0 | 206.5 | 220.0 | 197.3 |
| dispatch | 47.7 | 40.2 | 47.7 | 60.7 | 80.9 | 67.6 | 153.2 | 126.5 | 105.2 |
| pipeline | 9.5 | 9.7 | 9.7 | 65.1 | 395.7 | 35.4 | 184.2 | 117.5 | 49.4 |
| channels | 1.9 | 2.2 | 2.4 | 1.8 | 65.4 | 28.2 | 45.4 | 31.2 | 11.9 |
| interpreter | 2.1 | 2.2 | 2.4 | 2.1 | 51.1 | 26.2 | 45.2 | 32.0 | 11.8 |
| raytracer | 1.8 | 1.9 | 2.2 | 1.7 | 186.0 | 28.8 | 43.0 | 31.3 | 11.2 |
| logs | 78.4 | 36.8 | 36.9 | 123.4 | 313.3 | 303.4 | 392.9 | 132.9 | 144.1 |

Median of the timed runs, with their spread (slowest less fastest, as a share of the median):

| Benchmark | Dovy | C | Rust | Go | Java | C# | JavaScript | PHP | Python | C, checked |
|---|---|---|---|---|---|---|---|---|---|---|
| nbody | 0.276 s (23%) | 0.258 s (19%) | 0.191 s (36%) | 0.421 s (21%) | 0.389 s (26%) | 0.476 s (17%) | 0.426 s (48%) | 10.466 s (12%) | 18.820 s (6%) |  |
| spectral-norm | 0.487 s (27%) | 0.475 s (20%) | 0.437 s (21%) | 0.466 s (18%) | 0.637 s (25%) | 0.518 s (40%) | 0.819 s (31%) | 15.417 s (11%) | 47.697 s (4%) |  |
| binary-trees | 1.113 s (49%) | 1.394 s (21%) | 1.608 s (24%) | 2.516 s (18%) | 0.836 s (14%) | 1.356 s (9%) | 1.576 s (26%) | 12.260 s (16%) | 31.221 s (5%) |  |
| dot | 0.321 s (16%) | 0.313 s (21%) | 0.332 s (14%) | 0.310 s (27%) | 0.550 s (10%) | 0.379 s (21%) | 0.599 s (13%) | 6.068 s (13%) | 14.206 s (13%) |  |
| simd-dot | 0.161 s (32%) | 0.153 s (17%) | 0.281 s (25%) | 0.320 s (7%) | 0.519 s (19%) | 0.342 s (13%) | 1.836 s (8%) | 5.647 s (8%) | 28.060 s (7%) |  |
| quantized-dot | 0.056 s (58%) | 0.045 s (28%) | 0.060 s (61%) | 0.090 s (5%) | 0.176 s (33%) | 0.150 s (40%) | 0.210 s (38%) | 2.854 s (7%) | 12.256 s (8%) |  |
| hashmap | 0.196 s (86%) | 0.153 s (30%) | 0.240 s (48%) | 0.324 s (55%) | 0.515 s (12%) | 0.283 s (27%) | 0.717 s (18%) | 0.379 s (8%) | 1.379 s (14%) |  |
| words | 0.057 s (34%) | 0.048 s (13%) | 0.071 s (12%) | 0.065 s (35%) | 0.225 s (19%) | 0.120 s (10%) | 0.286 s (9%) | 0.142 s (35%) | 0.265 s (20%) |  |
| regex | 0.116 s (40%) | 0.235 s (7%) |  | 0.842 s (18%) | 0.325 s (22%) | 0.270 s (10%) | 0.189 s (8%) | 0.099 s (26%) | 0.362 s (24%) |  |
| fannkuch | 0.194 s (10%) | 0.237 s (14%) | 0.231 s (4%) | 0.205 s (14%) | 0.331 s (26%) | 0.247 s (39%) | 0.359 s (25%) | 2.536 s (17%) | 6.344 s (4%) |  |
| matmul | 0.059 s (18%) | 0.045 s (68%) | 0.060 s (40%) | 0.075 s (32%) | 0.150 s (16%) | 0.156 s (14%) | 0.216 s (14%) | 3.153 s (15%) | 11.404 s (4%) |  |
| stencil | 0.065 s (62%) | 0.061 s (23%) | 0.104 s (68%) | 0.138 s (36%) | 0.219 s (26%) | 0.197 s (33%) | 0.219 s (8%) | 3.477 s (23%) | 5.356 s (18%) |  |
| format | 0.068 s (65%) | 0.071 s (21%) | 0.112 s (73%) | 0.125 s (22%) | 0.252 s (8%) | 0.216 s (13%) | 0.197 s (24%) | 0.169 s (40%) | 0.324 s (59%) |  |
| append | 0.103 s (41%) | 0.098 s (17%) | 0.170 s (57%) | 0.311 s (41%) | 0.194 s (18%) | 0.109 s (28%) | 0.433 s (11%) | 0.350 s (5%) | 0.635 s (18%) |  |
| sort | 0.093 s (24%) | 0.303 s (18%) | 0.095 s (48%) | 0.613 s (8%) | 0.899 s (32%) | 0.631 s (36%) | 1.231 s (18%) | 2.818 s (22%) | 2.020 s (21%) |  |
| dispatch | 0.136 s (30%) | 0.133 s (13%) | 0.145 s (30%) | 0.263 s (32%) | 0.305 s (24%) | 0.221 s (30%) | 0.487 s (5%) | 2.103 s (6%) | 1.100 s (12%) |  |
| pipeline | 0.040 s (25%) | 0.034 s (5%) | 0.048 s (24%) | 0.141 s (22%) | 0.400 s (13%) | 0.274 s (4%) | 0.618 s (6%) | 1.039 s (15%) | 1.206 s (27%) |  |
| channels | 0.056 s (71%) | 0.276 s (9%) | 0.249 s (14%) | 0.052 s (16%) | 0.356 s (19%) | 0.292 s (15%) | 0.395 s (9%) | 0.157 s (39%) | 1.918 s (16%) |  |
| interpreter | 0.218 s (12%) | 0.237 s (37%) | 0.244 s (15%) | 0.203 s (31%) | 0.329 s (44%) | 0.331 s (3%) | 0.314 s (30%) | 3.063 s (15%) | 4.853 s (6%) |  |
| raytracer | 0.077 s (46%) | 0.088 s (32%) | 0.086 s (31%) | 0.140 s (38%) | 0.346 s (26%) | 0.310 s (5%) | 0.309 s (10%) | 8.041 s (8%) | 12.920 s (6%) |  |
| logs | 0.347 s (8%) | 0.278 s (9%) | 0.274 s (4%) | 0.666 s (32%) | 0.693 s (15%) | 0.965 s (13%) | 1.270 s (7%) | 0.669 s (9%) | 1.324 s (17%) |  |
| simd-clamp | 0.133 s (36%) | 0.149 s (14%) |  |  |  |  |  |  |  |  |
| saxpy | 0.150 s (13%) | 0.145 s (5%) |  |  |  |  |  |  |  |  |
| int-sum | 0.463 s (26%) | 0.376 s (24%) |  |  |  |  |  |  |  | 0.631 s (22%) |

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
| 2. Services | 3 to 5 days | 🔄 96% | A real web service in one binary at its performance targets, with release builds, SIMD and conveniences |
| 3. A Dovy compiler written in Dovy | 3 to 5 weeks | 🔄 31% | The compiler rewritten in Dovy in place of today's Rust one: it compiles itself, passes the whole conformance suite and builds programs faster than the Rust-written compiler |
| 4. Tools and plugins | 1 to 2 days | 🔄 97% | The language server and the IDE plugins for Android Studio, IntelliJ IDEA and VS Code |
| 5. Database proof of concept: Dovy-DB | 2 to 3 weeks | 🔄 98% | A multi-model transactional database written in Dovy, with row and column tables, isolation levels, row and table locks and deadlock detection, on one node and on a cluster |
| 6. Distributed cache and message broker: Dovy-Cache and Dovy-Stream | 1.5 to 2.5 weeks, after Phase 3 | ⬜ 0% | A distributed cache compatible with Redis clients and a message broker compatible with Kafka clients, written in Dovy on the database's cluster runtime, rebalancing when a node joins or is lost, benchmarked against Redis and Kafka |
| 7. AI proof of concept: Dovy-AI | 2 to 4 weeks | 🔄 25% | Dovy's own deep-learning stack, with native tensors, CUDA and Metal kernels and compiled autodiff, benchmarked against PyTorch |
| 8. Migration demo | 4 to 7 days | ⬜ 0% | A real Java service migrated, tests passing, benchmarks published |
| 9. Usable 0.x | 2 to 4 weeks | 🔄 12% | WebAssembly, embedded targets, Rust and JavaScript interop, stable APIs, outside users. Done: the package registry, serverless on Git (the package manager itself came with Phase 1) |
| 10. User interfaces: Dovy-UI | 3 to 5 weeks | ⬜ 0% | One UI toolkit drawing the same responsive interface on macOS, Windows, Linux, iOS, Android and the web ([chapter 30](spec/30-user-interfaces.md)) |
| 11. Stable release: every platform | 2 to 4 weeks | 🔄 2% | Every GPU backend, distributed pipelines and training, migration from PHP and Rust, full conformance suite, long-term support |
| **Total to 1.0, code complete** | **about 5.5 to 6.5 months** | **about 40%** | Outside users and an outside security review set the final date |

Phase 1 so far: the type checker, the Cranelift backend and `dovy run`; debug information and a debug adapter on every OS; enums, `match`, nullable types, `Result`, generics and traits; reference counting, strings, lists, maps, sets, weak references and a cycle collector; the runtime, with fibers on a multi-threaded scheduler, `async`/`await` with cancellation and timeouts, channels and `select`, `shared class`, failures that unwind, and console input; lambdas and closures. Percentages are weighted by each phase's estimated effort, and work counts only once it is on `main` with its tests passing.

## The specification

Start with [SPEC.md](SPEC.md). It links to:

- [Design foundations](spec/design-foundations.md): the 42 decisions that shape everything else, with the alternatives considered
- [A tour of Dovy](spec/00-tour.md): the language in fifteen minutes
- The language chapters, 1 to 14, and [distributed execution](spec/29-distributed-execution.md)
- The ecosystem chapters: interoperability, migration, standard library, tooling, testing, debugging and [built-in conveniences](spec/24-conveniences.md)
- [Semantic rules and conformance](spec/25-semantics.md), [versions, evolution and governance](spec/26-evolution.md) and [performance goals and benchmark gates](spec/27-performance.md)
- [Tutorials](tutorials/README.md): fourteen lessons, one level each, from your first program to concurrency, AI and user interfaces, every example tested
- [Getting started](docs/01-getting-started.md): build the tool, then create, build, run, check and debug a program today
- [Memory without a garbage collector](docs/02-memory-model.md): reference counting, moves, `inout`, cycles and arenas, compared with ownership and borrowing
- [Building by module](docs/03-building-by-module.md): the language, the database, the UI and the AI framework build separately, so you build only what you use
- [Collections](docs/04-collections.md): the trait tree from `Iterable` down, which collection to choose, their costs, and the thread-safe ones
- [Dovy for Python developers](docs/05-dovy-for-python-developers.md): the language from a Python developer's side, and the forms whose results differ (part of the porting kit)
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

**B - The specification and documentation** ([SPEC.md](SPEC.md), [`spec/`](spec/), and `docs/` when it exists) are licensed under [CC BY-NC-SA 4.0](LICENSE-DOCS): free to read, share, translate and adapt for non-commercial use. A paid book, course, training or certification that reproduces or adapts them needs a [commercial licence](COMMERCIAL-LICENSE.md) (12% royalty). Writing your own original material about Dovy needs no licence.

Contributions are accepted on the terms in [CONTRIBUTING.md](CONTRIBUTING.md#licence-of-contributions).

Dovy™ and the Dovy logo are trademarks of Nassim MOUALEK. The licences above do not grant rights to them; see [TRADEMARKS.md](TRADEMARKS.md).
