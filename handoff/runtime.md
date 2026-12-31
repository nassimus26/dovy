# Runtime and library: where this lane stopped

Stopped on 31 December 2026, 12:46 (Paris).

## Goal

Dovy's programs must be clearly faster than the same programs in the other
languages, by better work in the runtime and the standard library. This lane has
the runtime (`crates/dovy_runtime`), `Channel`, `List`, `Bytes`, `ByteBuffer`,
JSON, CSV and the rest of `std`. Other lanes had compiled code, maps and text, the
web server with its sockets, and Dovy-DB.

Rules: the same algorithm and equal work in every language, current versions,
release flags for all, no safety check removed to win. A gap that comes from
something Dovy does and the others don't is fine: write down what it costs and
gives, and work on the other gaps.

## Where the code is

- Branch `claude/runtime-speed-179871758232613`, commit `424d75800`.
- Based on `5e66db811`, which is in `main`. Not merged into `main`.

| Commit | What |
|---|---|
| `0d658bb16` | starting and awaiting a task takes one lock less |
| `9150acc76` | an object with one last reference is destroyed without the work list |
| `e4b353d97` | new `Channel`: items under a short lock, only those who wait use the monitor |
| `657d6f916` | release builds give small shared classes the same short lock |
| `424d75800` | a note in both compilers on the known fault below |

## Done, with figures

Linux x64, 4 cores, middle values. "Before" is the build with the first two
commits. `tasks` and `parcels` are in `bench/apps`.

| Program | before | now |
|---|---:|---:|
| `tasks`, 500,000 jobs, 30 rounds, x86-64-v3 | 434 ms | 293 ms |
| the same: Go 371, Rust 607, C 235 | | |
| `parcels`, 200,000 orders, its step with tasks | 195 ms | 110 ms |
| `tiny` below, a million very small tasks | 1,330 ms | 506 ms |
| `line alone`, one task sends and receives | 802 ms | 541 ms |
| `line pipe`, two tasks | 114 ms | 96 ms |
| `depot 1 1 1`, 8 million locks, one task | 156 ms | 86 ms |
| `depot 4 1 100`, four tasks, one object | 1,260 ms | 743 ms |
| `depot 4 32 20`, four tasks, 32 objects | 365 ms | 223 ms |

In `tasks` only Go and Dovy start a task for each job. Rust's and C's programs have
four threads and an atomic counter, so Go is the comparison of equal work.

The first commit gave about 5% on `tasks`; the second 3% fewer instructions in
havlak and 1.6% in json.

Slower than before:

- `line meet` 141 to 156 ms and `line one` 125 to 141 ms: two tasks that answer
  each other one by one.
- `line make`, making a channel: 99 to 121 ms for two million.
- Four tasks that do nothing but take one lock (`depot 4 1 1`): moves a lot, from
  a little faster to 1.7 times the time.

## Half done: a fault to repair first

`lockorder::shorten` (`crates/dovy_mir/src/lockorder.rs`) and `shortenLocks`
(`compiler/src/mir/lockorder.dovy`) choose the classes with a short lock. A class
and the class it extends have different numbers there. If all methods of an open
shared class are short and a class that extends it has a long one, an object of
the second gets the short lock from the inherited methods and the monitor from its
own. **A release build can then hang.** Dev builds are not concerned.

The repair: once the set `long` is complete, add to it every class above and
below a long one. The families are in `program.locks.kin` (Rust) and
`program.lockKin` (Dovy), used by `kin()` in the same two files. Do this before the
loop that renames the calls. Add a conformance program with such a pair of classes
beside `tests/conformance/run/shared_small.dovy`. The repair exists in unpublished
joined work, but not on this branch. Don't merge the branch without it.

## How the short lock works

- `dovy_rt_short_enter` and `_exit` in `fiber.rs`. Same word as the monitor, other
  protocol: one object must never see both.
- Its holder is not stopped by the scheduler (`Fiber.short`, read in
  `dovy_rt_preempt_poll`). Those that find it taken wait on their processor, and
  yield their thread after `SHORT_SPINS`.
- Nothing under it may wait, take a lock, loop or let go of an object. `plain`
  (Rust) and `plainSteps` (Dovy) list what is allowed.
- A class whose objects `locked(a, b)` takes keeps the monitor.
- In a recorded run both go to the monitor.
- `ChannelItems` in the prelude has it always, known by name in both compilers.

## Tested

On `657d6f916`, whose code is that of the last commit:

- `selfhost_mir`, `selfhost_lower`, `selfhost_llvm`, `monitor`, `recorded_objects`,
  `recorded_order`, `recorded_runs`, `recorded_turns`, `wasi`: pass.
- 273 conformance programs with tasks, locks or channels, with and without the
  search for leaks: all right in dev builds, 272 in release builds. `otel_profiles`
  misses "build seen" on a busy machine, as often without this work.
- The 35 programs `cluster_*` and `raft*`, release builds: right.
- `channel_crowd` 4,837 runs and `shared_small` 2,060 runs under load: none wrong.
- The runtime compiles for Windows x64 and macOS arm64.

Not tested: the full suites on this head, the full benchmark, any run on Windows,
macOS or Arm, and classes that extend each other (the fault above). All conformance
programs ran in dev builds only on the first two commits; the stable API test last
ran on the third.

## Next steps, in order

1. Repair the fault above in both compilers, with its test.
2. Merge the current `main`, then run the full suites.
3. Two tasks that answer each other: win back the 11 to 13%. The time goes to
   `ChannelItems` first and `ChannelWaits` after it, two locks where there was one.
4. Making a channel: it is two objects now.
5. Measure all programs of `bench/` again and look for any that became slower.
6. Known and open: `toml.encode` of a value with one list field gives an empty text.
   `tasks` on an overloaded machine can take much more memory; running started
   tasks before fresh ones while many hold stacks may help, but changes the order.

## Build and measure

```sh
DOVY_RUNTIME_TARGETS=wasm32-unknown-unknown,wasm32-wasip2 cargo build --release -p dovy_cli
target/release/dovy build --release --cpu x86-64-v3 tiny.dovy -o out/tiny
cargo test --release -p dovy_cli --test selfhost_mir     # 18 minutes on 4 cores
cargo test --release -p dovy_cli --test selfhost_llvm    # 28 minutes
cargo test --release -p dovy_cli --bin dovy stable_apis  # after a change of a public type
```

- Dovy's `tasks` has its size in the source (`SIZE`); the others take it as an
  argument, and without one run only 1,000 jobs. Go: `GOAMD64=v3 go build`. Rust:
  `-C opt-level=3 -C target-cpu=x86-64-v3 -C lto=fat -C codegen-units=1 -C panic=abort`.
  C: `clang -O3 -march=x86-64-v3 -pthread`.
- Stop everything else on the machine, let the programs take turns, 20 rounds or
  more, and take the middle value. Go's runs vary by a factor of 2: an early short
  measurement gave Go twice its real time.
- Give each compiler its own output folder: `.dovy-build` beside the output keeps
  objects.
- A changed runtime alone builds in 10 seconds inside `crates/dovy_runtime`; a
  self-hosted compiler takes it from `DOVY_RUNTIME_DIR`, a changed `std` from
  `DOVY_STD`, a changed prelude from `DOVY_PRELUDE`.

## Traps

- Never put a wait inside `epoch::flush`: deadlock.
- A new `dovy_rt_*` function goes into `crates/dovy_runtime_web` too. Then run
  `compiler/tools/components.py` and `compiler/tools/runtime.py`; don't edit what
  they write.
- Both compilers must make the same choices in the same order, or the `selfhost_*`
  tests fail.
- `waitUntil` shares one queue only if its condition reads nothing but fields of
  `self`. With a parameter or a method call, many waiting fibers get slow.
- A derived `show()` is lowered even if nothing calls it. A pass over all methods of
  a class must look at the reached ones (`reach`).
- Run changes to freeing both with and without `DOVY_CHECK_LEAKS`: the paths differ.
- `tls_between` and `http_early_answer` miss their time on a busy machine.

## Tried without gain

- A ring without locks for the channel: stuck when a sender loses its processor.
- A ring written in the runtime: level with the list in Dovy.
- Longer or shorter spinning in the monitor; the lock and the count in two objects;
  the hot fields of `Fiber` first. The cost is the queue of the monitor itself.
- `SHORT_PAUSE` at 256, 1,024 or 4,096: no clear difference.

## Programs used above

`tiny.dovy`:

```kotlin
const SIZE: Int = 1000000
fun one(i: Int, c: Channel<Int>) { c.send(i * 7) }
fun main() {
    let c = Channel<Int>(capacity = 1024)
    let sp = async {
        var jobs: List<Task<Unit>> = []
        for i in 0..<SIZE { jobs.add(async { one(i, c) }) }
        for j in jobs { await j }
    }
    var t = 0
    for _ in 0..<SIZE { t += c.receive() ?? break }
    await sp
    print(t)
}
```

`line.dovy` (argument: make, alone, meet, one or pipe):

```kotlin
fun main(args: List<String>) {
    let kind = args[0]
    if kind == "make" {
        var n = 0
        for i in 0..<2000000 {
            let c = Channel<Int>(capacity = 1)
            c.send(i)
            n += c.receive() ?? 0
        }
        print(n)
        return
    }
    if kind == "alone" {
        var n = 0
        let c = Channel<Int>(capacity = 100)
        for i in 0..<20000000 {
            c.send(i)
            n += c.receive() ?? 0
        }
        print(n)
        return
    }
    let cap = if kind == "meet" { 0 } else if kind == "one" { 1 } else { 256 }
    let (a, b) = (Channel<Int>(cap), Channel<Int>(cap))
    if kind == "pipe" {
        let t = async {
            for i in 0..<3000000 { a.send(i) }
            a.close()
        }
        var n = 0
        for x in a { n += x }
        await t
        print(n)
        return
    }
    let t = async {
        for x in a { b.send(x + 1) }
        b.close()
    }
    var n = 0
    for i in 0..<300000 {
        a.send(i)
        n += b.receive() ?? 0
    }
    a.close()
    await t
    print(n)
}
```

`depot.dovy` (arguments: tasks, objects, work between two locks):

```kotlin
shared class Depot {
    var parcels: Int = 0
    var minutes: Int = 0
    pub fun pass(late: Int) {
        parcels += 1
        minutes += late
    }
    pub get check: Int = parcels * 1000003 + minutes
}
fun main(args: List<String>) {
    let (tasks, depots, work) = (args[0].toInt() ?? 1, args[1].toInt() ?? 1, args[2].toInt() ?? 0)
    let all = List.generate(depots) { _ -> Depot() }
    var ts: List<Task<Int>> = []
    for t in 0..<tasks {
        ts.add(async { run(t, tasks, work, all) })
    }
    for t in ts { await t }
    var c = 0
    for d in all { c += d.check }
    print(c)
}
fun run(t: Int, tasks: Int, work: Int, all: List<Depot>): Int {
    let depots = all.count
            var x = t + 1
            for i in 0..<(8000000 / tasks) {
                for _ in 0..<work { x = (x * 1103515245 + 12345) % 2147483648 }
                all[(x >> 8) % depots].pass(i & 7)
            }
    return x % 2
}
```
