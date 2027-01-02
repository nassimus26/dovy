# Performance

Dovy is compiled ahead of time to machine code, and its performance is checked continuously: every change to the compiler runs a benchmark suite against the same programs in other languages, C first, and a release is blocked by a missed target or a regression of more than 2%. This guide is about making your own programs fast: how to measure, what the compiler does for you, what it tells you, the costs to know, and the traps to avoid. The [benchmarks](https://dovy.cc/#benchmarks) show the measured results.

The timings on this page were measured on a 4-core cloud container, with release builds; the programs themselves are part of the compiler's test suite and print what is shown.

## Measure first, and measure release builds

| Build | Command | Backend | For |
|---|---|---|---|
| Dev | `dovy build`, `dovy run` | Cranelift | Fast compiles, full debug information, extra checks |
| Release | `dovy build --release` | LLVM | Speed: inlining, vectorization, link-time optimization |

A dev build can be ten times slower than a release build, so never time one. Build once, then time the binary, so the compile time is not counted:

```text
dovy build --release app.dovy -o app
time ./app < typical-input.txt
```

For one function rather than a whole program, write a `bench` block and run `dovy bench`; `dovy bench --compare main` shows what your branch changed, and `dovy bench --cpu-profile` where the time goes ([testing guide](14-testing.md#performance-tests-and-benchmarks)).

Run it a few times and take the best: the first run pays for a cold disk cache. Compare against `DOVY_THREADS=1` to see how much parallelism helps, and measure with the input sizes production sees, since a quadratic algorithm hides behind small inputs.

## Profiling a program

`dovy profile` records a running program, dev or release, with no flag or restart, on macOS, Linux and Windows:

```text
dovy monitor                       # the Dovy programs that run, with their process ids
dovy profile cpu 4711 --for 30s    # where the processor's time goes
dovy profile cpu -- ./app input    # starts the program and records all of it
```

It prints the functions and lines that cost the most, and writes the recording (`profile-4711.dovyrec`) and a page with a flame graph beside it. Ask the question you have:

| Question | Command |
|---|---|
| What keeps the processor busy? | `dovy profile cpu` |
| The program is slow and the processor is idle: what does it wait for? | `dovy profile cpu --wall`, then `dovy profile locks` for who held a lock |
| What allocates so much? | `dovy profile memory` |
| What is all this memory, and what keeps it alive? | `dovy profile heap`, twice, then `dovy profile diff` on the two recordings |
| Which line of this function? | `dovy profile show profile-4711.dovyrec --source .` prints the source with the weight of each line |

A recording also says what the processor counted meanwhile: `3.9 G instructions, 0.9 per cycle`. Few instructions per cycle mean that it waits, mostly for memory. On Linux, `--event` then finds the lines that make it wait:

```text
dovy profile cpu --event cache-misses -- ./app input    # or branch-misses, instructions, cycles, page-faults
```

| System | What the processor's counters give |
|---|---|
| Linux | Instructions, cycles, cache misses and mispredicted branches, and `--event`. Ubuntu and some others close them to programs: `sudo sysctl kernel.perf_event_paranoid=2` opens them until the next start. Most virtual machines and containers hide them, and `dovy` says so; `page-faults` works there too |
| macOS | Instructions and cycles, the system's work for the program included; none in a virtual machine |
| Windows | Cycles |

The work of a task counts for what started it: under `handleRequest` in the flame graph is also what its `async { }` blocks did. The spans of your program (`trace.span("load order") { ... }`, `@Traced`) are in the recording too, with how many there were and how long they took.

`dovy profile memory` ends with the objects that hold each other in a circle, which only the cycle collector could free: `Node -> Node -> Node: link (src/main.dovy:9)`. Make one of the references `weak`, and they go as soon as nothing else uses them. `DOVY_CHECK_CYCLES=1 ./app` says the same when the program ends.

To open a recording in another tool:

```text
dovy profile export app.dovyrec --format speedscope    # https://www.speedscope.app
dovy profile export app.dovyrec --format pprof         # go tool pprof, Pyroscope
dovy profile export flight.dovyrec --format chrome     # https://ui.perfetto.dev: what `dovy profile dump` wrote, along the time
```

`otlp`, `folded`, `json` and `html` are the others.

`dovy monitor 4711` shows the same live, in the terminal or with `--web` as a page.

### In the editor and the debugger

In a version after 0.5.8, VS Code and the IntelliJ plugin show the last recording in the sources: each line that was measured ends with its share, `62.0% · 1.24 s`, or the bytes it allocated. It counts the line with what it calls. A line you changed since the program was built shows nothing. **Show or Hide the Times of the Last Recording** in VS Code's command palette, and **Tools > Show Times of the Last Recording in Sources** in IntelliJ, hide them.

The same version records a program while you debug it: the debugger's toolbar has a button that starts a recording and one that stops it and opens it. Stop at breakpoints as you like: the time the program is stopped does not count. Start and stop the recording while the program runs; at a breakpoint the debugger refuses, and says so. Two things to know:

- The debugger runs a dev build, and each sample passes through it. Use it to find what a program does between two points, and `dovy profile` or Run with Profiling on a release build for how long it takes.
- A recording is lost when the program ends before you stop it.

Other editors can do the same: [the debug adapter's requests and the language server's commands](../spec/20-debugging.md#formats-and-integration).

## What the optimizer did: `--explain`

`--explain` writes, by source line, what the optimizer did and what it left: calls inlined, loops vectorized, and the checks, reference-count operations and allocations left inside loops, each with the reason.

```kotlin dovy preview
fun saxpy(a: f32, x: List<f32>, y: List<f32>): List<f32> {
    var out = y
    for i in 0..<x.count {
        out[i] = a * x[i] + out[i]
    }
    return out
}

fun sumSquares(xs: List<Int>): Int {
    var sum = 0
    for x in xs {
        sum += x * x
    }
    return sum
}

fun main() {
    var x: List<f32> = []
    var n: List<Int> = []
    for i in 0..<1024 {
        x.add(f32(i))
        n.add(i)
    }
    print(saxpy(2.0, x, x)[10])
    print(sumSquares(n))
}
```

```text
dovy build --release --explain saxpy.dovy -o saxpy
What the optimizer did to `f2`, by source line (chapter 27.3).
5 calls inlined, 3 loops or blocks vectorized.
Left in loops: 5 checks, 0 reference-count operations, 2 allocations.

f2.dovy:4  in saxpy
    left in a loop: index check
f2.dovy:11  in sumSquares
    left in a loop: overflow check
f2.dovy:12  in sumSquares
    left in a loop: overflow check
f2.dovy:21  in main
    inlined `List.add<f32>` into `main`
    left in a loop: list growth, which may allocate (in `List.add<f32>`)
    left in a loop: overflow check (in `List.add<f32>`)
f2.dovy:22  in main
    inlined `List.add<Int>` into `main`
    left in a loop: list growth, which may allocate (in `List.add<Int>`)
    left in a loop: overflow check (in `List.add<Int>`)
f2.dovy:24  in main
    inlined `saxpy` into `main`
    inlined `List.get<f32>` into `main`
f2.dovy:25  in main
    inlined `sumSquares` into `main`
(no source line)  in main
    vectorized: vectorized loop (vectorization width: 4, interleaved count: 1)
    vectorized: vectorized loop (vectorization width: 4, interleaved count: 2)
    vectorized: vectorized loop (vectorization width: 2, interleaved count: 2)
```

Reading it:

- **Vectorized** loops process 2 to 8 elements per instruction. The `saxpy` loop and the integer sum of squares were vectorized.
- **Left in a loop: overflow check** is the price of integer overflow failing instead of wrapping. In sums, the compiler checks a block of elements at once, so the loop still vectorizes; in other loops it costs a compare and a branch.
- **Left in a loop: index check** means the compiler could not prove `out[i]` is in range. Loops over `0..<x.count` where only `x` is indexed are proven; here `out` is another list, so its index stays checked.
- **List growth, which may allocate** in a building loop is expected; it is amortized, each list doubling when full.
- A floating-point sum (`sum += a[i] * b[i]` over `f64`) is **not** vectorized: floats must be added in the order written, or the result changes. Use `Simd<f64, N>` lanes ([AI and numbers](13-ai-and-numbers.md)) when you accept a different rounding.

## What a function costs

`dovy check --costs NAME` lists what a function does that its text does not show. The answer is the same in every build:

```kotlin dovy
// file: stock/src/main.dovy
fun restock(shelf: List<Int>, extra: Int): List<Int> {
    var next = shelf
    for i in 0..<next.count {
        next[i] += extra
    }
    return next
}

fun main() {
    let shelf = [3, 1, 4]
    print(restock(shelf, 10))
    print(shelf)
}
```

```text
stock$ dovy check --costs restock
restock (src/main.dovy:2)
  5  next[i] += extra  check always: that the result fits `Int`
                       copy of the buffer if shared: it was taken from `shelf`, grows with next.count
                       allocation if it is copied
  total: nothing outside loops; in the loop of line 4: 1 allocation if, 1 buffer copy if, 1 check always
```

Here `next` starts as the caller's list, so the first change copies it if the caller still holds it.

To be sure that a cost never comes back, write it on the function. The compiler then refuses a change that brings it in, even in a function that is called from there:

| Annotation | The function never |
|---|---|
| `@NoCopy` | Copies a buffer you did not ask to copy. `xs.copy()` is still allowed |
| `@NoCount` | Counts a reference to an object |
| `@NoAlloc` | Allocates memory |
| `@NoFail` | Fails |
| `@NoSuspend` | Waits |

```kotlin dovy
class Player(pub let name: String, pub var score: Int)

@NoCount @NoCopy
fun best(players: List<Player>): Int {
    var top = 0
    for p in players {
        top = max(top, p.score)
    }
    return top
}

fun main() {
    print(best([Player("Ada", 7), Player("Grace", 9)]))
}
```

```text
9
```

With `@NoCopy` on `restock`, the build stops and says why:

```text
error: `restock` is `@NoCopy`, but it may copy the buffer of `next` (line 6): it was taken from `shelf`
```

Read more: [hidden costs](../spec/33-costs-states-compatibility.md), and `@NoAlloc`, `@NoFail` and `@NoSuspend` in the [concurrency guide](09-concurrency.md).

## Which tensor operations: `DOVY_TENSOR_PROFILE`

A profiler shows the loop a model spends its time in, not which product or which layer's shape ran it. Set `DOVY_TENSOR_PROFILE=1` when running a compiled program that uses `tensor` or `ml`, and it writes to standard error, as it ends, what each operation took, by kind and shape; `DOVY_TENSOR_PROFILE=path` writes that to a file. No rebuild is needed, and without the variable an operation only looks at one flag.

```text
operation             shape                               calls   total ms    ms/call   share   parts  GMAC/s
a.t @ b               312x3840 by 104                        20      50.29     2.5145   10.5%   11.0    49.5
a * b                 2496 in rows of 104, rank 2         20800      42.96     0.0020    9.0%    1.0
```

A product reads `rows x inner by columns` (`96 of ...` for a batch), and `.t` marks an operand read across its rows. `parts` is how many pieces the parallel loop shared out for a call: `1.0` means it ran on one thread, which is worth a look when the operation is large. `GMAC/s` is billions of multiply-adds a second. The first line gives the time in these operations and the time from the first of them to the end of the program: the difference is spent elsewhere. An operation is timed on the thread that asks for it, so those of several tasks at once add up to more than the time that passed, and `parts` counts the loops of all of them.

`chain` is an expression of several element-wise operations computed in one pass.

Three things the table often shows in a model written by hand, and what `tensor` has for each:

- Many calls of a small operation on the same small shape (a recurrent cell written with tensors makes about forty results a step). `gruGates(gi, gh, h)` and `lstmGates(gi, gh, c)` give a step's gates and next state in one pass, `gruGatesBackward` and `lstmGatesBackward` the way back; `ml`'s `GRU` and `LSTM` use them.
- `a.t @ b` followed by `a += b` on the same shape: a weight's gradient made, then added. `grad.accumulateProduct(a, b)` (`Parameter.accumulateProduct` in `ml`) sums the product where the gradient is.
- `a @ b.t` with one or two rows at a few GMAC/s: a layer applied to a batch of one or two reads all of its weights for a few sums, at the pace memory gives them. Nothing in the program is wrong; a larger batch costs almost nothing more.

## The other build options

| Option | What it does |
|---|---|
| `--cpu native` | Uses every instruction of this machine; `x86-64-v3`, `armv9`, `apple-m1` and others name a baseline for the machines you ship to |
| `--pgo prod.dovyrec` | Profile-guided optimization with a recording that `dovy profile cpu` made of a running program, any release build of it |
| `--pgo auto` | The same with the project's `bench` blocks, which the build runs and records first |
| `--pgo record`, then `--pgo <dir>` | The same with exact counts: build a slower program that records a profile as it runs, then build with that profile |
| `--size-report` | Lists what the binary contains, by package and function, and what made each part reachable |
| `--timings` | Says how long each phase of the build took |

```text
dovy profile cpu 4242 --for 60s -o prod.dovyrec  # the program that serves, as it is
dovy build --release --pgo prod.dovyrec app.dovy # pgo: 97% of the samples matched (5214 of 5375, 1 recording)
```

Repeat `--pgo`, or give a directory of `.dovyrec` files, to add up several recordings: each counts by its samples. A few thousand samples of typical work say enough; a recording with a few dozen knows only the hottest lines. The sources may have changed since: functions are found again by name and file, and their lines where they moved to. The build says how many of the samples still matched, and warns when it is under half; code that did not match is optimized as without a profile. Recordings of waits, memory or the heap are refused, since they do not say where the processor's time goes.

With counts instead of samples:

```text
dovy build --release --pgo record app.dovy      # the program writes its profile into app.pgo/
./release/app < typical-input.txt
dovy build --release --pgo app.pgo app.dovy
```

`--pgo record` does not work on Windows yet; the other two do not need it. With any profile, the build also warns about checks and allocations left in the loops where the time goes.

PGO helps most where the hot paths depend on the data (parsers, interpreters, routers), by laying out and inlining for the paths the profile saw. `--cpu native` helps numeric loops most, by letting them use AVX2 or AVX-512; do not use it for binaries you ship to other machines.

## Costs to know

| Operation | Cost |
|---|---|
| A `value` (struct) | Inline: no allocation, copied by value. Building a list of 10,000 small values and summing a field took 1 to 2 ms here, against 8 to 13 ms for the same with `class` instances, which are each allocated and counted |
| `List`, `Map`, `Set` passed or assigned | Free until one side changes it (copy on write); then one copy |
| A class instance | One allocation and a reference count; counts are removed where ownership does not change |
| `s += x` on a `String` | **Copies the whole string**: see the trap below |
| A function call | Usually inlined in release builds; a call through `any Trait` is an indirect call |
| A fiber (`async`) | About a microsecond to start; parking and waking a few microseconds |
| A `Channel` send or receive that does not wait | About 20 ns; 65 ns per item between two fibers ([Producers and consumers](21-producer-consumer.md#performance)) |
| An object lock (`shared class` method) | An uncontended atomic operation; contended, a park |
| Integer overflow and index checks | A compare and a branch each, often hoisted or vectorized away |

## Trap: building strings with `+=`

Strings are immutable values, and `s += x` makes a new string with a copy of `s`. In a loop, that copies the growing string on every step: time grows with the square of the length. Appending 200,000 short parts took **32 seconds** with `+=`, and **8 milliseconds** with a `StringBuilder`, which grows one buffer in place. Use a builder, or collect the parts in a list and `join` them once:

```kotlin dovy
value Row(id: Int, name: String, total: Int)

// Builds a CSV report in one buffer: each append adds to the end, so the
// whole report costs one pass, however many rows it has.
fun report(rows: List<Row>): String {
    let out = StringBuilder()
    _ = out.append("id,name,total\n")
    for r in rows {
        _ = out.append("${r.id},${r.name},${r.total}\n")
    }
    return out.build()
}

fun main() {
    var rows: List<Row> = []
    for i in 1..50000 {
        rows.add(Row(i, "customer$i", i * 3 % 1000))
    }
    let csv = report(rows)
    print("${csv.byteCount} bytes")
    print(csv.split("\n").take(3))
    // A list of parts and one join is the other linear way.
    let names = rows.take(5).map { it.name }
    print(names.join(";"))
}
```

```text
1172302 bytes
[id,name,total, 1,customer1,3, 2,customer2,6]
customer1;customer2;customer3;customer4;customer5
```

A few `+=` on short strings are fine; the trap is a loop whose string keeps growing. An in-place append for strings that only one variable holds is on the compiler's list, after which `+=` in a loop will be linear too.

## Using every core

`parMap` spreads independent work over the cores. Counting the primes below 4,000,000 in 64 chunks with `parMap` took 0.30 s on 4 cores, against 1.09 s with `DOVY_THREADS=1`: 3.7 times faster. The rules that make parallelism pay:

- **Chunks big enough to outweigh starting a fiber**: at least tens of microseconds of work each. Split a million small items into a few hundred chunks, not a million tasks.
- **More chunks than cores**, so a core that finishes early takes another chunk (the scheduler steals work).
- **No shared hot spot.** Workers that all update one `shared class` serialize on its lock; return results and combine them, or use a `Counter` ([Thread-safe collections](22-thread-safe-collections.md)).
- **I/O-bound work scales with fibers, not cores**: `parMap(limit = 50)` for 50 requests in flight.

## Writing fast code

- **Prefer values for data.** `value` types live inline in lists and on the stack. Use a `class` when the object has an identity or is shared and changed in place.
- **Split hot fields into columns.** A loop that reads one or two fields of every element of a large list loads the whole value each time. `@Soa value Particle(...)` declares `ParticleSoa`, a list of particles kept as one list per field: `ps.x[i] += ps.vx[i] * dt` reads two plain `List<f64>`, which the optimizer vectorizes, while `ps[i]`, `add` and `for p in ps` still work on whole particles.
- **Let pipelines fuse.** `xs.filter { }.map { }.sum()` runs as one loop, without lists in between, when its lambdas only compute; `--explain` shows chains that did not fuse.
- **Index steadily.** A loop `for i in 0..<xs.count` that reads `xs[i]` has its index check removed; one that indexes several lists by `i` or `i + k` is checked once before the loop.
- **Use the wavefront kernels for alignment tables.** `text.localAlignmentScore(a, b)` (Smith-Waterman), `text.globalAlignmentScore(a, b)` (Needleman-Wunsch) and `math.dtw(xs, ys)` fill their tables an anti-diagonal at a time in `Simd` lanes, four to six times faster than the row-by-row loop. In your own `Simd` loops, `a.wrappingAdd(b)` on integer lanes skips the overflow check of each lane.
- **The usual edit-distance function is recognised.** A function that computes the Levenshtein distance of two strings' bytes with the two-row Wagner-Fischer loop, written the usual way, runs as the bit-parallel algorithm with the same result, several times faster. Mark it `@AsWritten` to measure the loop itself.
- **Reserve when you know the size.** A list that grows to a known size can be built with `map` over another list of that size, or with `StringBuilder(capacity = n)` for text, which allocates once.
- **Avoid needless conversions.** Formatting numbers and parsing text cost hundreds of instructions; keep data in its typed form until the edge of the program.
- **Use the right collection.** A `Map` lookup is O(1); a `List.indexOf` is O(n). A `SortedMap` gives ordered iteration and range queries in O(log n).
- **No pauses.** There is no garbage collector, so latency does not jump when memory fills; a long chain of objects released at once is freed by the thread that releases it, so drop huge structures off the request path if their size matters.

## A BLAS library for large products: `DOVY_BLAS`

Large matrix products of `f32` tensors run on Dovy's own kernels. On a Mac with Apple silicon, Apple's Accelerate library also has the processor's matrix unit, which only it reaches: `DOVY_BLAS=accelerate ./model` sends products of a million multiply-adds or more to it. Elsewhere, `DOVY_BLAS=/path/to/libopenblas.so` does the same with any library that has `cblas_sgemm`. It is off by default: the library adds in its own order, so the last digits of results change. `sh bench/ai/matmul/blas.sh dovy` prints both speeds, and the cores each keeps busy, on your machine.

## Memory

A block of 2 MiB or more (a large tensor, a long list) asks Linux for 2 MiB pages, so first touching 16 MiB is 8 page faults rather than 4096, and so does the memory that small objects are taken from, once a program holds more than 8 MiB of it; the system gives them where transparent huge pages are `madvise` or `always` and ignores the request elsewhere. `DOVY_LARGE_PAGES=0` runs a program without asking, for a host where finding large pages stalls.

Freed blocks of 1 MiB or more are kept for the next request of their size, so a loop that takes the same arrays again (a training step) does not ask the system for them each time. A program holds at most its peak of live large blocks and as much again and an eighth. `DOVY_KEEP_PERCENT=n` lowers that bound to `n` percent of the peak, live and kept blocks together (150 keeps half the peak at most beside it, 100 keeps a freed block only while less than the peak is live): less memory at the price of page faults, for a program near the limit of its machine. `memory.release()` gives all of it back at once, with the free top of the heap: call it between two phases (after an update of a model, before the next), and what the program holds between them falls to what is live, at the price of the next phase's page faults.

`DOVY_CHECK_LEAKS=1` makes a program report anything still allocated at exit (`DOVY_CHECK_LEAKS=list` also lists each block left, with its drop function, which `atos` or `addr2line` names, and what it holds). With it, memory that was given back is also kept aside for a while, so a program that still used it, through C code for example, ends with a message instead of reading another object. The cycle collector frees cycles of class instances that are no longer reachable. A memory **budget** caps what a part of a program may hold (a cache, a query, the uploads in progress) and refuses to grow past it, so a burst of large requests is refused instead of exhausting the machine. Budgets nest: a child refuses when either it or its parent would exceed its limit.

```kotlin dovy
import dovy.memory.{Budget}

// Each upload may hold at most 1 MB while it is processed, and all of them
// together at most 2 MB: a burst of large uploads is refused, not run out of memory.
fun handle(all: Budget, name: String, size: Int): String {
    let upload = all.child(1_000_000, name)
    use lease = upload.reserve(size).ok() ?? return "$name: refused ($size bytes)"
    return "$name: accepted, ${all.usedBytes} bytes in use"
}

fun main() {
    let uploads = Budget(2_000_000, "uploads")
    print(handle(uploads, "a.csv", 400_000))
    print(handle(uploads, "b.csv", 1_500_000))
    // Two uploads in progress hold 1.8 MB between them.
    let first = uploads.reserve(900_000).ok() ?? fail("reserve")
    let second = uploads.reserve(900_000).ok() ?? fail("reserve")
    print(handle(uploads, "c.csv", 400_000))
    first.close()
    second.close()
    print(handle(uploads, "c.csv", 400_000))
    print(uploads)
    print("refusals ${uploads.refusals}")
}
```

```text
a.csv: accepted, 400000 bytes in use
b.csv: refused (1500000 bytes)
c.csv: refused (400000 bytes)
c.csv: accepted, 400000 bytes in use
uploads: 0 of 2000000 bytes (peak 1800000)
refusals 1
```

`memory.stats()` reports what the allocator holds, by size class, and what each budget uses. `runtime.stats()` (package `runtime`) gives the runtime's counters, kept in every build at a cost of about 2% at worst: blocks and bytes allocated and freed by size class, cycle-collector runs and pauses, fibers started and finished, scheduler switches, steals and blocking calls, lock waits, bytes read and written, and the process's CPU time and memory. Read it twice and compare: its counters only grow. The [memory model](02-memory-model.md) explains reference counting, copy on write, weak references and the cycle collector.

## A checklist before you optimize

1. Profile a release build with realistic input; find the one loop that matters.
2. Read `--explain` for that loop: vectorized? checks left? allocations left?
3. Look for quadratic patterns: `+=` on strings, `indexOf` or `contains` on lists inside loops, `insert(0, x)`.
4. Turn classes that are only data into values.
5. Split independent work with `parMap`, in chunks.
6. Only then try `--cpu`, PGO, `Simd`, or a lower-level rewrite.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
