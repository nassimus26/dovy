<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/dovy-logo-dark.svg">
    <img alt="Dovy" src="assets/logo/dovy-logo-light.svg" width="440">
  </picture>
</p>

# Dovy

**Write it like Python or Kotlin. Run it faster than C. Ship it as one file.**

*Power, clarity or speed? Dovy refuses to choose.*

Dovy is a statically typed, compiled language for code that has to be quick to write *and* fast to run: AI and numeric work, web services, and the systems underneath them. One language, from the first script to the production cluster.

- **Concise as a script.** Types are inferred, there is no boilerplate, no lifetimes to annotate and no garbage-collector pauses.
- **Native speed by design.** LLVM code generation, SIMD, tensors and GPU kernels are part of the language, and every change is benchmarked against C.
- **Safe without ceremony.** No null crashes and no data races, locks checked for deadlocks at compile time, and deterministic memory through reference counting.
- **Concurrency that scales out.** Lightweight fibers use every core, and the same model runs across machines.
- **One binary, any target.** Linux, macOS, Windows, WebAssembly and microcontrollers, shipping only the code the program actually uses.
- **Bring your code with you.** Verified migration from Java (Spring Boot, JPA) and Python, plus direct C interop, so existing systems move instead of being rewritten.

**Website:** [dovy.cc](https://dovy.cc), with interactive benchmark charts · **Author:** Nassim MOUALEK

[![Buy Me a Coffee](https://img.shields.io/badge/Buy%20Me%20a%20Coffee-support-FFDD00?logo=buymeacoffee&logoColor=black)](https://buymeacoffee.com/mknassim)

> Throughout this page, ✅ means it works today, 🔄 that it is being finished, and 🎯 that it is planned. Measured results are in [Measured](#measured-the-same-programs-in-twelve-languages) and in full in [bench/README.md](bench/README.md); the [performance targets](#performance-targets) are the bar every release must meet.
>
> **Licence:** the compiler and tools are MIT or Apache 2.0; the specification and documentation are CC BY-NC-ND 4.0 ([details](#licence)).

## Why another new language?

Because today a team has to choose which half of a good language it wants.

- **Easy languages are slow or heavy.** Interpreted languages are pleasant to write and slow to run. Languages on a virtual machine run fast once warm, but they pay with start-up time, memory headroom, garbage-collection pauses and a runtime that must be installed next to the program.
- **Fast languages are hard.** Systems languages give native speed and predictable memory, but ask every developer to satisfy a borrow checker or manage memory by hand. Most application teams cannot afford that learning curve for business code.
- **The fastest languages are unsafe.** Most serious vulnerabilities in C and C++ programs are memory bugs, and U.S. agencies now ask that new software be written in memory-safe languages. Dovy is memory-safe by default, with no garbage collector and no borrow checker, and keeps existing C and C++ behind `unsafe`: [what is guaranteed, and where it stops](docs/29-memory-safety.md).
- **Productivity lives in frameworks, not in the language.** Validation, configuration, dependency injection, serialization and HTTP endpoints usually come from large frameworks built on runtime reflection. They make startup slow, push errors from build time to run time, and stop programs from being compiled ahead of time.
- **Nobody rewrites a working system.** A new language is only adopted for new projects, because moving an existing code base means a manual rewrite that no business will pay for.

## Quick start

Install `dovy` for your system (0.x releases):

| System | Command |
|---|---|
| macOS (Homebrew) | `brew install nassimus26/dovy/dovy` |
| macOS, Linux (script) | `curl -fsSL https://dovy.cc/install.sh \| sh` |
| Debian, Ubuntu (apt) | `curl -fsSL https://dovy.cc/apt.sh \| sudo sh` then `sudo apt install dovy` |
| Fedora, RHEL (dnf) | `sudo curl -fsSLo /etc/yum.repos.d/dovy.repo https://nassimus26.github.io/dovy-packages/rpm/dovy.repo` then `sudo dnf install dovy` |
| Windows (PowerShell) | `irm https://dovy.cc/install.ps1 \| iex` |
| Windows (Scoop) | `scoop bucket add dovy https://github.com/nassimus26/dovy-packages` then `scoop install dovy` |
| Windows (winget) | `winget install NassimMoualek.Dovy` (once Microsoft has accepted the package) |
| macOS, Linux (Nix) | `nix profile install github:nassimus26/dovy-packages` |
| Containers | `docker run --rm -v "$PWD":/work ghcr.io/nassimus26/dovy run` (also `dovy:alpine`, `dovy-db`, `dovy-cache`, `dovy-broker`, on ghcr.io, quay.io and docker.io) |

Homebrew also works on Linux. Each way, its requirements and direct downloads are on the [download page](docs/24-tools-and-plugins.md#install-the-dovy-command). `dovy` carries the standard library and the runtime, and links programs with your platform's C toolchain. Then:

```bash
dovy new hello && cd hello
dovy run                      # Hello, Dovy
```

To build it from source instead, with Rust 1.97 or newer ([details](docs/01-getting-started.md#1-install-the-tool)):

```bash
git clone https://github.com/nassimus26/dovy.git
cd dovy && cargo build && export PATH="$PWD/target/debug:$PATH"
```

From source, `cargo build` builds the language alone; the database, the UI and the other modules are built only when asked for ([Building by module](docs/03-building-by-module.md)). `dovy run file.dovy` also works on a single file. This program compiles and runs today:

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
| Readable code or fast code | Concise syntax, compiled ahead of time to machine code, with no virtual machine and no JIT warm-up | ✅ Cranelift for dev builds, LLVM for release builds |
| An easy language for AI or a fast one | Portable SIMD, tensors, GPU kernels for every vendor and automatic differentiation, all native and readable, with vendor GPU libraries called at full speed | ✅ SIMD, tensors, compiled autodiff, `@Kernel` on CUDA and Metal; 🔄 MLIR fusion; 🎯 ROCm, Vulkan and WebGPU kernels |
| Automatic memory or predictable memory | Reference counting optimized at compile time: no tracing collector, no collector pauses, no borrow checker | ✅ |
| Safety or an escape hatch | No null dereferences, no data races, no use after free, checked arithmetic, with `unsafe` blocks for the lowest layers | ✅ |
| Simple concurrency or scalable concurrency | Millions of lightweight fibers, blocking-style code and structured concurrency. `async { }` starts a task where you want concurrency, but no function is ever marked `async`, so libraries never split into blocking and non-blocking versions | ✅ |
| Native binaries or portability | Native builds for macOS, Linux and Windows on x64 and arm64, plus WebAssembly for browsers and the edge, all cross-compiled from any machine | ✅ six native targets and iOS; 🔄 WebAssembly and Android |
| A small language or a productive one | Validation, serialization, configuration, dependency injection, HTTP controllers, checked SQL, caching and retries built in and resolved at compile time | ✅ |
| A new language or your existing code | `dovy migrate` translates existing projects automatically and checks the result against the project's own tests | 🔄 Python's porting kit; 🎯 Java, PHP and Rust |

The bet is that **automatic, verified migration** is what lets a new language reach real systems, and that **native performance with an easy language** is what makes the move worth it.

## A complete service

> 🔄 The built-in conveniences of [chapter 24](spec/24-conveniences.md) compile today: validation, JSON, configuration, controllers, repositories with SQL checked at build time, injection, events, schedules, logs and metrics, each tested in [`tests/conformance/run`](tests/conformance/run). This exact file also needs the last pieces of Phase 3, such as row mapping with `@Derive(Row)` and a database that controllers share across threads. The [tutorials](tutorials/README.md) and the [website](https://dovy.cc/) show services that run today.

A complete web service: configuration, storage, an HTTP API, events, a scheduled job, logging and metrics, in one file. Words starting with `@` are annotations: the compiler reads them and generates the code they describe at build time, so nothing is looked up by reflection at run time.

```kotlin dovy
import dovy.observe.log
import dovy.time.{Duration, Instant}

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
- **REST with JSON is the default**; the same components can also be served as gRPC (from `import dovy.format.proto`) and GraphQL (schema derived from the types), see [24.5](spec/24-conveniences.md#what-a-service-speaks).

The result is one executable that starts in milliseconds, or, with one line in `dovy.toml`, an executable plus libraries loaded only when first used.

## Architecture

- **Compiler** ✅, written twice: in Dovy itself under [`src/compiler/`](src/compiler/), which compiles itself to a fixed point and passes the whole conformance suite, and in Rust under [`src/compiler-rs/`](src/compiler-rs/), where it started: a lossless parser (`dovy_syntax`), name resolution and a bidirectional type checker with exhaustiveness and shareability checks (`dovy_hir`), a mid-level IR where reference counting is inserted and then optimized away (`dovy_mir`), Cranelift for quick dev builds and LLVM for optimized release builds ✅, and MLIR for tensors and GPU kernels 🔄, all behind one backend interface ([21.8](spec/21-implementation.md#218-three-backends-one-behaviour)).
- **Runtime** ✅, a small library linked into each binary, not a virtual machine (`dovy_runtime`): the allocator, reference counts, a per-fiber cycle collector, fibers on a multi-threaded scheduler, channels, timers and blocking I/O on I/O threads. Work stealing and guaranteed preemption ✅; `io_uring`, `kqueue` and IOCP networking ([11.1](spec/11-concurrency.md#111-fibers)).
- **Memory model** ✅: values are copied (copy-on-write for collections), objects are reference counted, and the compiler removes most count updates through borrowing, moves and reuse. Cycles are collected per fiber with no global pause, and shared objects must be acyclic or use `weak`. Why this is memory safe without a borrow checker, case by case: [10.11](spec/10-memory.md#1011-why-safe-code-is-memory-safe-without-a-borrow-checker); compared with ownership and borrowing: [Memory without a garbage collector](docs/02-memory-model.md).
- **Tests**: a [conformance suite](tests/conformance/) of programs with their exact expected output, and every example in the specification is parsed on every change.

## Project structure

```text
src/
  compiler/       the compiler written in Dovy
  compiler-rs/    the compiler written in Rust, the runtime and the `dovy` command
  std/            the standard library
  packages/       packages published apart from the standard library
    drivers/      drivers for other databases: postgres, mysql, sqlite, mongo, migrate
products/
  db/             Dovy-DB
  cache/          Dovy-Cache
  broker/         Dovy-Broker
  flow/           Dovy-Flow: flow, flow-web, flow-studio
  ui/             Dovy-UI
  3d/             Dovy-3D
```

| Folder | What it holds |
|---|---|
| [`src/compiler/`](src/compiler/) | The compiler written in Dovy, by stage under `src/`: `syntax`, `hir`, `types`, `check`, `mir`, `lower`, `codegen`, `driver`. Start here to read how Dovy compiles |
| [`src/compiler-rs/`](src/compiler-rs/) | The compiler written in Rust, stage by stage (`dovy_syntax`, `dovy_hir`, `dovy_mir`, `dovy_codegen_llvm`, ...), the runtime (`dovy_runtime`) and the `dovy` command (`dovy_cli`) |
| [`src/std/`](src/std/) | The standard library, one folder per package: `http`, `json`, `sql`, `time`, ... The groups `format`, `interop`, `observe`, `ai` and `media` give a second name to the packages that belong together |
| [`src/packages/`](src/packages/) | Packages published apart from the standard library; [`drivers/`](src/packages/drivers/) holds the drivers for other databases |
| [`products/`](products/) | The six products, each in its folder: [`db/`](products/db/), [`cache/`](products/cache/), [`broker/`](products/broker/), [`flow/`](products/flow/), [`ui/`](products/ui/), [`3d/`](products/3d/) |
| [`spec/`](spec/), [`docs/`](docs/), [`tutorials/`](tutorials/) | The specification, the documentation and the tutorials, whose examples the tests run |
| [`tests/`](tests/) | The conformance suite: programs with the output the specification requires |
| [`bench/`](bench/) | The benchmarks and their method |
| [`editors/`](editors/), [`tools/`](tools/), [`registry/`](registry/), [`hosting/`](hosting/) | Editor plugins, scripts for releases and the site, the template of a package index, and `dovy serve` for hosted pages |
| [`site/`](site/) | The pages of dovy.cc |

## The ecosystem: six products written in Dovy

Each product is a project of its own in this repository, built only when asked for, and each proves the language on the workload it is meant for.

| Product | Replaces | Status | What works today |
|---|---|---|---|
| [Dovy-DB](products/db/) | PostgreSQL, MongoDB | ✅ | SQL on the PostgreSQL protocol, documents, vectors, full-text search, geo, graphs and time series in one transaction; Raft replication, sharding and online rebalancing; hot backups and encryption at rest |
| [Dovy-Cache](products/cache/) | Redis | ✅ | Redis clients connect unchanged (redis-py's suite passes 958 tests against three nodes); online resharding, failover and scripts in Dovy |
| [Dovy-Broker](products/broker/) | Kafka | ✅ | Kafka clients connect unchanged; Raft-replicated partitions, exactly-once transactions and tiered storage |
| [Dovy-AI](ai/) | PyTorch | 🔄 92% | Native tensors, compiled gradients, layers and optimizers, `@Kernel` on CUDA and Metal; a 12.7-million-parameter transformer trains as fast as PyTorch on the CPU (0.52–0.59 s a step against 0.52–0.55 s) in 887 MB against 1.5 GB |
| [Dovy-UI](products/ui/) | Flutter | 🔄 98% | One reactive, responsive interface drawn by its own GPU renderer on Vulkan (Linux and Android), native Metal (macOS and iOS), Direct3D 12 (Windows) and WebGPU or WebGL 2 (the web), redrawing only what changed, with the CPU renderer as fallback |
| [Dovy-Flow](products/flow/flow/) | Airflow, Celery, Sidekiq | ✅ | Workflows of steps that wait for each other, with a history, past dates and web pages; and background jobs added in your transaction. What fails is tried again, and what dies with its machine is taken over ([docs](products/flow/flow/docs/README.md)) |

More on each at [dovy.cc/ecosystem](https://dovy.cc/ecosystem.html).

Beside the products, libraries of their own: [Dovy-3D](products/3d/) (`dovy3d`) reads and writes PLY, OBJ, glTF and STL meshes, renders them on the CPU, and shows them in Dovy-UI's `Viewport3D` widget, on the GPU where the window has one ([docs](products/3d/docs/README.md)).

## The ambition: the best language for AI, the web and mathematics

> Much of this section works today: `Simd`, `Tensor`, compiled gradients, the `ml` package and `@Kernel` on CUDA and Metal are on `main`, and a 12.7-million-parameter transformer trains as fast as PyTorch on the CPU with 40% less memory ([bench/ai/large](bench/ai/large/README.md)). ROCm, Vulkan and WebGPU kernels and the layer library at PyTorch's breadth are still being built; [Implementation status](#implementation-status) says when each part lands.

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
- `@Kernel` compiles the same Dovy code for CUDA and Metal today, and for ROCm, Vulkan and WebGPU next.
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

`dovy migrate` has the language model of your choice translate whole projects from **Java, Python, PHP and Rust**, guided by a porting kit that ships with the compiler, then runs the projects' own tests and differential runs against the result and keeps only what passes ([chapter 16](spec/16-migration.md)).

## Measured: the same programs in twelve languages

Thirty-eight programs in Dovy, C, Rust, Go, Zig, Mk, Blood, Java, C#, JavaScript, PHP and Python, each language at its best and on its latest release (1 January 2027): twenty-five kernels and thirteen whole programs that use many parts of a language at once (JSON, graph search, half a million lightweight tasks, a map-reduce over four threads, an interpreter, a ray tracer, a log report, a parcel service). Over all of them Dovy is faster than C on average: C takes 1.07x its time, Rust 1.14x, Zig 1.16x, Mk 1.21x, Blood 1.34x and Go 1.51x, with C#, Java, JavaScript, PHP and Python further behind. Without the three that measure libraries more than compilers, C takes 0.99x: level. On the whole programs C is still ahead (0.97x, and 0.93x in a second run), most of all on counted references and maps that hold lists; Rust takes 1.10x and Zig 1.09x. The charts, every number and how they are measured: [bench/README.md](bench/README.md) and [dovy.cc](https://dovy.cc/benchmarks.html).

## Performance targets

> These are the gates every release must pass: the benchmark suite runs on every change and its results are published with the losses ([chapter 27](spec/27-performance.md)).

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
- ✅ **Traits** that cover interfaces and abstract classes in one construct, with optional state, built-in delegation, and static and dynamic dispatch.
- ✅ **Enums with data and exhaustive `match`.**
- ✅ **Lambdas, closures and fibers**, with `async`/`await`, channels, `select`, timeouts and `shared class`.
- ✅ **Data classes without boilerplate.** No getters and setters; `@Data`, `@Builder`, `@Key`, `@Hidden` and generated equality, hashing, printing and copying.
- ✅ **Operator overloading** through a fixed set of traits, `@` for matrix products and multi-dimensional slicing, for mathematics and AI.
- 🔄 **Native AI and numerics.** Portable `Simd<T, N>` vectors, `Tensor`, `@Differentiable` gradients and the `ml` package work today, with `@Kernel` functions on CUDA and Metal; fusion through MLIR, kernels for ROCm, Vulkan and WebGPU, and the full set of vendor library bindings are coming.
- ✅ **Compile-time code** instead of runtime reflection or macros: annotations, compile-time reflection and `@Derive`.
- 🔄 **Interoperability** with C, Python and Go libraries today (Go both ways), and C++, Rust and Java next, with the C ABI as the hub.
- 🔄 **Migration**: Python's porting kit is done; Java next, then PHP and Rust.
- 🔄 **Single or modular builds.** One static executable by default (✅); any dependency can instead be a dynamic library, loaded at startup or lazily on first call, changed with one line in `dovy.toml`; plugins with stable, versioned interfaces ([23.9](spec/23-targets-and-execution.md#239-libraries-dynamic-linking-and-plugins)).
- 🔄 **Collections and streams.** `List`, `Map` and `Set` work today; persistent and concurrent variants, pipelines fused into single loops, and one `Seq` type for lazy, asynchronous, parallel, push-based and I/O streams with backpressure are coming ([chapter 28](spec/28-collections-and-streams.md)).
- ✅ **Dependencies from GitHub**, by URL and version tag, locked by commit and checksum, with vendoring and offline builds; C, C++, Python, Java, Rust and npm libraries fetched from their own ecosystems through the same `dovy.toml` ([chapter 12](spec/12-modules-and-packages.md#124-dependencies-versions-and-resolution)).
- ✅ **One program, many machines.** Fibers, channels, supervision and structured concurrency extend across a cluster: remote tasks and objects, channels with backpressure over the network, only checked data crossing machines, failure in the types, rolling upgrades proved compatible before deployment, and whole clusters simulated deterministically in tests ([chapter 29](spec/29-distributed-execution.md)).
- 🔄 **One tool**, `dovy`: build, run, check, debug, test, format, document, manage packages and serve pages work today; profile, monitor and migrate from Java are coming.

## Implementation status

The same steps are on [dovy.cc](https://dovy.cc/roadmap.html).

| Step | Done | What it gives you |
|---|---|---|
| 0. Foundation | ✅ 100% | Native "hello world" on macOS, Linux and Windows |
| 1. Core language | ✅ 100% | The whole language compiles and runs natively, with a debugger |
| 2. Tools and plugins | ✅ 100% | The language server and the IDE plugins for Android Studio, IntelliJ IDEA and VS Code |
| 2.1 Container images | ✅ 100% | Dovy and every product as images on ghcr.io, Quay.io and Docker Hub; static builds that run on the smallest images, Alpine or empty |
| 3. Services | ✅ 100% | A real web service in one binary, with release builds, SIMD, conveniences and REST, gRPC and GraphQL APIs |
| 4. A Dovy compiler written in Dovy | ✅ 100% | The compiler rewritten in Dovy in place of today's Rust one: it compiles itself, passes the whole conformance suite and builds programs faster than the Rust-written compiler |
| 5. Ecosystem | 🔄 97% | Six products written in Dovy that prove it on real workloads, each a step of this phase |
| 5.1 Database: Dovy-DB | ✅ 100% | A multi-model transactional database written in Dovy, with row and column tables, isolation levels, row and table locks and deadlock detection, on one node and on a cluster |
| 5.2 Distributed cache: Dovy-Cache | ✅ 100% | A distributed cache compatible with Redis clients, written in Dovy on the database's cluster runtime, rebalancing when a node joins or is lost, benchmarked against Redis |
| 5.3 Message broker: Dovy-Broker | ✅ 100% | A message broker compatible with Kafka clients, written in Dovy on the database's cluster runtime, rebalancing partitions when a node joins or is lost, benchmarked against Kafka |
| 5.4 Deep learning: Dovy-AI | 🔄 92% | Dovy's own deep-learning stack, with native tensors, CUDA and Metal kernels and compiled autodiff, benchmarked against PyTorch |
| 5.5 User interfaces: Dovy-UI | 🔄 98% | One UI toolkit drawing the same responsive interface on macOS, Windows, Linux, iOS, Android and the web ([chapter 30](spec/30-user-interfaces.md)) |
| 5.6 Workflows and jobs: Dovy-Flow | 🔄 95% | Workflows and background jobs without a second system: kept in PostgreSQL, MySQL, SQLite or Dovy-DB, on any number of machines, with web pages and an editor. Left: tests on macOS and Windows |
| 6. Smart compiler: proves what the code already says | 🔄 99% | A type can carry a condition (`type Port = Int where it in 1..65535`), an ordinary `if` becomes a proof, and a check the compiler proves is removed. The design is in ([chapter 32](spec/32-facts.md), [chapter 33](spec/33-costs-states-compatibility.md)); the first two of three stages are built in both compilers, and the third in part |
| 7. Version 0.6 | 🔄 89% | WebAssembly, embedded targets, Rust crates and Python packages added in one step, native Dovy libraries first, JavaScript interop, scripts run by a live app without a rebuild ([chapter 31](spec/31-scripting.md)), performance in depth, stable APIs, outside users. Done: the package registry, serverless on Git (the package manager itself came with Phase 1); Go interop, both ways; most of configuration in depth (find usages and rename into config files, quick fixes, values per profile, background reload) |
| 8. Version 0.7: every platform and every GPU | 🔄 31% | Every GPU backend, distributed pipelines and training, migration from PHP and Rust, full conformance suite, long-term support |
| **Total to 0.6** (phases 0 to 5 and 7; the smart compiler, step 6, is part of 0.6 and not counted here yet) | **about 96%** | Everything a team needs every day, with nothing needed from outside the project |

## The specification

Start with [SPEC.md](SPEC.md). It links to:

- [Design foundations](spec/design-foundations.md): the 42 decisions that shape everything else, with the alternatives considered
- [A tour of Dovy](spec/00-tour.md): the language in fifteen minutes
- The language chapters, 1 to 14, and [distributed execution](spec/29-distributed-execution.md)
- The ecosystem chapters: interoperability, migration, standard library, tooling, testing, debugging and [built-in conveniences](spec/24-conveniences.md)
- [Semantic rules and conformance](spec/25-semantics.md), [versions, evolution and governance](spec/26-evolution.md) and [performance goals and benchmark gates](spec/27-performance.md)
- [Tutorials](tutorials/README.md): eighteen lessons, one level each, from your first program to concurrency, AI, user interfaces, calling Go, scripting and web pages, notebooks, and background jobs, every example tested
- [Getting started](docs/01-getting-started.md): build the tool, then create, build, run, check and debug a program today
- [Memory safety: what Dovy guarantees, and where it stops](docs/29-memory-safety.md): each bug class with its rule and tests, the C and C++ boundary, other languages, and the U.S. guidance on memory-safe languages
- [Memory without a garbage collector](docs/02-memory-model.md): reference counting, moves, `inout`, cycles and arenas, compared with ownership and borrowing
- [Building by module](docs/03-building-by-module.md): the language, the database, the UI and the AI framework build separately, so you build only what you use
- [Collections](docs/04-collections.md): the trait tree from `Iterable` down, which collection to choose, their costs, and the thread-safe ones
- [Dovy for Python developers](docs/05-dovy-for-python-developers.md): the language from a Python developer's side, and the forms whose results differ (part of the porting kit)
- [First projects](docs/first-projects/README.md): designs for a sharded multi-model database and the genta AI rewrite, the Dovy features each needs
- [The roadmap](https://dovy.cc/roadmap.html)

## Built with Dovy

[Dovy CRM](https://github.com/nassimus26/dovy-crm) is the first real project written in Dovy: a sales CRM for several products, in one native executable, with its data in an embedded [Dovy-DB](products/db/) and email sent through Amazon SES (AWS request signing written in Dovy, MIME from the standard library). It is open source under MIT or Apache-2.0.

## Migration service

Besides running `dovy migrate` locally, projects can be migrated through a hosted website, or through the same service installed inside a company's own network. Both run the same open-source tool. Details are in [chapter 16](spec/16-migration.md#1611-the-migration-service).

## Contributing

Issues and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to build and test, and the terms of contributions.

## Support

If Dovy is useful to you, you can support its development at [buymeacoffee.com/mknassim](https://buymeacoffee.com/mknassim).

## Licence

<img align="left" hspace="24" alt="Dovy app icon" src="assets/logo/dovy-app-icon-gradient-512.png" width="120">

Copyright (c) 2026 Nassim MOUALEK.

| What | Licence | In short |
|---|---|---|
| Compiler, runtime, standard library, tools (`src/compiler-rs/`, `tests/`) | MIT or Apache 2.0, at your option | Use it for anything, commercial products included |
| Specification and documentation (`SPEC.md`, `spec/`, `docs/`) | CC BY-NC-ND 4.0 | Read and share unchanged for non-commercial use; language models may learn from them; no book, article or course may be based on them without written permission |
| Programs you write in Dovy | Yours | Your source code is yours, under any licence you choose. A compiled program contains Dovy's runtime and standard library, so distributing it means including Dovy's licence notice; `dovy build` writes that file for you |

**A - The Dovy compiler, runtime, standard library and tools are licensed under:**

- The MIT License ([LICENSE-MIT](LICENSE-MIT)), or
- The Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option. The copyright and licence notices, and the [NOTICE](NOTICE) file for the Apache licence, must be kept as those licences require.

**Distributing a program built with Dovy.** Every compiled Dovy program contains parts of the runtime and standard library. Whoever distributes the program, as a binary, a container image, an installer or embedded in a device, must include Dovy's copyright notice and licence text with it, as the MIT and Apache licences require. There is no runtime exception. `dovy build` writes a `THIRD-PARTY-NOTICES.txt` next to the program with Dovy's notice and those of every dependency built into it, and `dovy licences` prints it, so complying means shipping that file. A program that only runs on your own servers is not distributed, and needs nothing.

**B - The specification and documentation** ([SPEC.md](SPEC.md), [`spec/`](spec/), and `docs/` when it exists) are licensed under [CC BY-NC-ND 4.0](LICENSE-DOCS): free to read and to share unchanged for non-commercial use, and open to language models, which may learn from them, and from the code, to answer questions about Dovy and write Dovy code. They are the author's creative work: no book, article, course or other publication may be based on them, written by a person or generated by a model, without written permission. Commercial use needs a [commercial licence](COMMERCIAL-LICENSE.md) (12% royalty).

Contributions are accepted on the terms in [CONTRIBUTING.md](CONTRIBUTING.md#licence-of-contributions).

Dovy™ and the Dovy logo are trademarks of Nassim MOUALEK. The licences above do not grant rights to them; see [TRADEMARKS.md](TRADEMARKS.md).
