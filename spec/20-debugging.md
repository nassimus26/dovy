# 20. Debugging and observability

[Back to the index](../SPEC.md)

Debugging support from the first release is a **Locked** requirement. The details are **Locked** as well.

## 20.1 Debug information

- Every backend emits DWARF, so `lldb` and `gdb` work on Dovy binaries directly. Windows builds emit PDB.
- Dev builds are unoptimized: every variable is visible and every line can hold a breakpoint.
- Release builds can keep debug information (`debug = true`), stored in a separate file so the binary stays small. Optimized code may hide or merge some variables.
- Function and type names are shown as written in the source, not in a mangled form.

## 20.2 The debugger

`dovy dap` implements the Debug Adapter Protocol for VS Code, IntelliJ and other editors.

| Feature | |
|---|---|
| Breakpoints | Line, conditional, hit count, log points, on function entry, on `fail` |
| Stepping | Over, into, out, to cursor; stepping skips runtime internals |
| Data | Locals, fields, watches, expression evaluation, changing a variable |
| Data breakpoints | Stop when a field or variable changes |
| Readable values | Strings, collections, enums, nullable types, `Result`, `Decimal`, dates and tensors shown as values, not as raw memory |
| Call stack | Per fiber; see 20.3 |
| Generated code | Step into what `@Derive` and wrapping annotations produced, shown as source |
| Migrated code | Show and step through the original Java, Python, PHP or Rust lines |
| Foreign code | Step from Dovy into C, and see Python frames in a mixed stack |

Status, generated code: a method an annotation generates with `quote` ([13.9](13-annotations-and-comptime.md#139-writing-your-own-annotations)) is debugged on the lines of the quote, in the file that declares the annotation, in both compilers: line breakpoints on the quote, stepping statement by statement, and locals. Release builds give those lines too. What the compiler writes itself for `@Data`, `@Builder`, `@Derive` and `@Soa` is debugged in a generated file: each build writes that code as Dovy text in `generated/NAME.generated.dovy` beside its output (`.dovy-build/` for a single file, `target/dev/` for a project) and gives it its positions there. A breakpoint on the line of the annotation stops in each member written for it, shown in that file; stepping goes line by line with the locals, and stepping out returns to the program's file. The VS Code and IntelliJ plugins close the generated file once the debugger is out of it. Not yet: `==` and `hash` of `@Data`, which have no Dovy code, and wrapping annotations, stay at the line of the annotation and are stepped over as one line; the compiler written in Dovy does not write the generated file.

## 20.3 Fibers in the debugger

With thousands of fibers, a list of OS threads is useless. The debugger works in terms of tasks:

- The task tree: each task, its parent, its children and its state (running, waiting on I/O, waiting on a lock, waiting on a channel, cancelled).
- The stack of any fiber, running or parked.
- For a waiting fiber, what it waits for and who holds it.
- The **logical stack**: the chain of `async` calls that led here, across fibers, so a failure in a child task shows where the task was started.
- Stepping stays on the current fiber. Other fibers keep running or are held, as chosen.
- Deadlock detection: when every fiber in a scope is waiting, the debugger and the runtime report the cycle of locks and channels.

Status: parked and ready fibers are shown as threads by `dovy dap`, named `fiber N`, beside the carriers' OS threads, each with its whole stack (Dovy frames, lines and variables); a parked fiber whose carrier, with nothing else to run, waits on its stack is that carrier's thread, with the same stack. The runtime keeps its live fibers in a list a debugger reads, `dovy_debug_fibers` (the field offsets, the stack size and the newest fiber), and `dovy dap` loads an lldb operating-system plugin that walks it when the program stops and gives each fiber off its carrier the registers its last switch saved, so lldb unwinds it with the program's own tables (x64 and Arm64; Windows waits for the PDB debugger). Not yet: the task tree, what a waiting fiber waits for, logical stacks, holding other fibers while stepping, and deadlock cycles in the debugger.

## 20.4 Stack traces

```
failure: index 12 out of range for list of 10 elements
  at orders.pricing.discount        src/orders/pricing.dovy:58
  at orders.pricing.price           src/orders/pricing.dovy:31
  at orders.api.checkout            src/orders/api.dovy:77
  ── task started at ──
  at orders.api.checkoutAll         src/orders/api.dovy:112
  at main                           src/main.dovy:19
```

A failure prints the stack of its fiber followed by the stack where the task was started. Traces are symbolized from the debug file, so release binaries shipped without symbols can still be decoded afterwards.

A WebAssembly program, which cannot read its engine's stack, prints the same trace, in a release too: a failure collects it on its way out, one place for each function it leaves. So the trace of a failure that `catchFailure` gives ends where it was caught.

## 20.5 REPL and hot reload

- `dovy repl` can attach to a paused program and evaluate expressions in the current frame.
- `dovy run --watch` replaces the code of changed functions in a running dev build. State is kept when the layout of types has not changed.
- Scripts that a shipped program loads at run time are reloaded when their files change, in release builds too ([31.6](31-scripting.md#316-hot-reload)).

## 20.6 Runtime inspection

A running program can expose a local diagnostics endpoint (off by default):

| Query | Shows |
|---|---|
| Tasks | Count by state, the longest waits, the task tree |
| Memory | Live bytes by type, allocation rate, cycle-collector activity |
| Scheduler | Carrier threads, run-queue length, time spent in foreign calls |
| Dump | The stack of every fiber, written to a file |

`SIGQUIT` (or the platform equivalent) prints every fiber's stack.

**Status:** done on macOS, Linux and Windows (x86-64 and Arm64), for both compilers, without a flag. On macOS and Linux the endpoint does not exist until a tool attaches: `dovy monitor PID` leaves the file `/tmp/dovy-UID/PID.attach` and sends `SIGURG`, which a program that does not expect it ignores; the runtime then listens on `/tmp/dovy-UID/PID.sock`, in a directory only the user can open, and answers the counters, the stack of every fiber (running ones included), the tree of tasks (`dovy monitor PID --tasks`: each fiber under the one that started it, its state and how long it has waited), every live block with what holds it, and the profilers of 20.9. Windows has no such signal: a program that has run for half a second (a second, when it never waits) listens by itself on `%LOCALAPPDATA%\dovy\PID.sock`, a Unix socket in a directory of the user's, and removes it when it ends; the answers are the same. On macOS and Linux `SIGQUIT` prints the stacks on standard error, unless the program or a library handles that signal; `DOVY_DIAGNOSTICS=off` leaves both signals alone. `[profile] monitor = false` in `dovy.toml` builds the program without the endpoint, the profilers and the flight recorder of 20.9, which makes it 55 to 75 KB smaller: it runs as with `DOVY_DIAGNOSTICS=off`, `dovy monitor` and `dovy profile` say that it does not answer, and the counters of 20.10 stay.

A program on another machine is reached when it serves its diagnostics itself, with `runtime.remote`; nothing is served unless it does:

```dovy
import runtime.remote

// A port of its own, for whoever has a certificate that `clients` signed.
async { remote.serve(9465, host = "0.0.0.0", tls = tls.copy(clients = authority)) }

// Or a route of the application's server, for whoever has the token.
let app = remote.mounted(router, token)
```

`dovy monitor --remote https://HOST:9465` and `dovy profile cpu --remote ...` then take the address in place of the process id, and do all that they do on this machine: the live console, heap snapshots and every profiler. They show the certificate of `--cert` and `--key`, or send the token of `--token-file` or `DOVY_MONITOR_TOKEN`; `--ca` names who signed the program's own certificate. `serve` refuses to start with neither a token nor `clients`, and without TLS on an address that other machines reach; a token has 32 bytes or more and is compared in constant time. The tool refuses to send one in the clear except to its own machine, such as through a tunnel. The requests are messages of a WebSocket at `/dovy/diagnostics`, and a profiler stops when the tool leaves.

## 20.7 Post-mortem

A crash writes a core file that `lldb`, `gdb` and `dovy dap` can open with the same views: fibers, readable values and logical stacks. `dovy debug core <file>` opens it directly.

## 20.8 Sanitizers

Dev builds accept `--sanitize address`, `--sanitize thread` and `--sanitize leak`. Safe Dovy code cannot trigger them; they exist to find errors in `unsafe` blocks and in foreign code.

## 20.9 Profiling

**Status:** in progress, roadmap step 7.3. Done on macOS, Linux and Windows, for both compilers, attached to a running dev or release program by its process id (`dovy_cli`'s `monitor` test):

- `dovy profile cpu PID [--for 30s] [--hz 99]`: samples of the running fibers, the inlined functions expanded and the runtime's and C's functions named, as tables of functions and lines, a flame graph and a `.dovyrec` file; `show`, `diff`, and `export` to HTML, folded stacks and pprof.
- `dovy profile locks PID`: waits for locks, channels, conditions, tasks and calls to C, with their count, time and stack. A wait counts when it ends, and a wait for a lock that has not ended counts for the time it has lasted, so a fiber that never gets the lock shows. `carrier` is the time a ready fiber waited until a carrier ran it. The fibers that held a lock are listed apart, by where they let it go, with the time they kept the first fiber of its queue waiting.
- `dovy profile wall PID [--hz 10]`: wall-clock time, off the processor too: the stack of every fiber at each look, with what a parked one waits for as its innermost frame. A look reads every stack, so it is taken ten times a second unless asked otherwise.
- `dovy profile memory PID [--all]`: allocations by site, one for each 512 KiB or every one, and what of them is still live, by type and by site. Its recording is kept beside the page; `dovy profile diff` compares two, by type and by site: what one recording saw allocated and not freed, not the whole heap.
- `dovy profile heap PID`: every live block of the program by type, by what holds it and by path (`Item < List<Item> < main (shop.dovy:12)`), and a graph of the paths. The process copies itself, as `fork` does, and the copy looks at the heap; the program stands still while the copy is made, 3 to 20 ms with 2 million blocks. Windows makes no such copy: there the program stands still for the whole look, which grows with the number of blocks. A block counts once, for a shortest path to a global value or to the stack of a fiber; one that only a cycle holds is listed so. A stack is read conservatively: a word that is the address of a block counts as a reference, so a value no longer used can show as held by a function that still runs. `dovy profile diff` compares two snapshots.
- `dovy profile tasks PID`: what each task does, waiting included, in a flame graph where a task is under the one that started it.
- `dovy profile annotate FILE [SOURCE]`: the source of a recording, each line with its own share of the samples and with what it calls.
- The flight recorder, on in every program that waits or has other fibers: stacks at 20 Hz while the program runs, and less and less often, down to once a second, while it only waits; waits of 1 ms or more (at most 1,000 a second), the stack of one allocation for each 512 KiB or more allocated between two looks (it finds the places that allocate; their shares also follow the time spent there, so `dovy profile memory` is what measures them), runs of the cycle collector, live memory and fibers each second, in a ring of 2 MiB. `dovy profile dump PID` reads it, and a program that ran for 10 seconds or more writes it to `/tmp/dovy-UID/PID.dovyrec` (`%LOCALAPPDATA%\dovy\PID.dovyrec` on Windows) when it ends with an uncaught failure, a stack overflow or a memory fault. `DOVY_FLIGHT_RECORDER=off` turns it off. On `channels` with 20 million items, one carrier, its cost was within the noise of the measuring machine (about 1% of processor time).

Left: off-CPU time in the CPU profile (`--wall`), hardware counters, the kind of code; the holder's stack of a lock and the delay between ready and running; the cycles the collector frees, by type; `runtime.profile`, `--pgo` from a recording, the editors, `--profile` for tests and benchmarks.

Profiling is part of the runtime, not an add-on. Every build, release builds included, carries what the profilers need: frame pointers, the function and line table of 20.4, and the runtime's event hooks. Nothing has to be rebuilt or restarted to profile a program. This section is **Locked**.

### Flight recorder

Every program runs with a flight recorder on by default. It keeps the last stretch of the program's life in per-carrier ring buffers in memory:

- CPU samples at a low rate (20 Hz by default), with fiber-aware stacks.
- Sampled allocations (one sample per 512 KiB allocated by default), with the allocating stack and type.
- Fiber events: creation, blocking, waking, and waits longer than 10 ms with what they waited on.
- Lock and channel waits longer than 1 ms, with the holder's stack when known.
- Cycle-collector runs, their duration and the bytes they freed.
- Foreign calls longer than 1 ms, and the runtime's own counters (heap size, live fibers, run-queue length) once per second.

Its cost is normative: **under 1% of CPU time and under 8 MiB of memory** on the benchmark suite of [chapter 27](27-performance.md), measured by the benchmark gates. A release that exceeds it is blocked like any other missed target.

The recording is written to a `.dovyrec` file on demand (`dovy profile dump <pid>`, the diagnostics endpoint of 20.6, or `runtime.profile.dump()`), on an uncaught failure, and on a crash signal, where it is written next to the core file. `--flight-recorder off` and `[profile] flight-recorder = false` in `dovy.toml` turn it off; the size of the buffers and the rates are configurable there too:

```toml
[profile.flight-recorder]
rate = 50          # looks at the stacks, a second: 1 to 100, 20 when not given
size = "8 MB"      # a power of two from 1 MB to 64 MB, 2 MB when not given
```

`DOVY_FLIGHT_RECORDER=on` turns the recorder on for one run of a program built without it, and `off` turns it off.

### CPU profiler

`dovy profile cpu` samples at 99 Hz by default (configurable up to 10 kHz) using the platform's timer signal or performance counters. Each sample records:

- The stack of the running fiber, with inlined functions expanded from the debug information, and the logical stack of the task that spawned it (11, structured concurrency), so a sample inside a worker is attributed to the request that started it.
- The carrier thread, and whether the time was spent in Dovy code, foreign code, the runtime, reference counting or the cycle collector.
- Off-CPU time: a fiber that is parked records its wait as a sample of the wait's kind, so `dovy profile cpu --wall` shows where time goes, not only where the processor goes.
- Hardware counters where the platform exposes them: cycles, instructions, cache and branch misses (`--event cache-misses`).

Output is a flame graph (interactive HTML, and the folded-stack text format), a top-functions table, and source lines annotated with their share of samples. `dovy profile diff a.dovyrec b.dovyrec` shows a differential flame graph.

### Allocation and heap profiler

`dovy profile memory` records allocations by site, type and stack, sampled at a configurable rate or exact with `--all`. It reports:

- Allocation rate and bytes per site, and the live heap by type and by retaining path (which roots keep it alive).
- Reference-count traffic per site: retains and releases that the compiler could not remove, with the reason, linked to the `--explain` report of [chapter 27](27-performance.md).
- **Retain cycles.** The cycle collector reports every cycle it frees, by the types and fields that form it and the stack that allocated it, so a leak that only the collector catches is visible and can be fixed with a `weak` field. `--cycles strict` makes such a cycle a warning at exit in dev builds.
- Leaks: objects still live at exit, with their allocating stacks.
- Heap snapshots (`dovy profile heap <pid>`), and the comparison of two snapshots by type and by site.

### Lock and contention profiler

`dovy profile locks` records every lock, `Atomic` retry loop, channel and `sync` collection ([28.4](28-collections-and-streams.md#284-thread-safe-collections)) that made a fiber wait: the waiter's stack, the holder's stack, the wait time and the hold time. It reports the most contended locks, the longest holders, and fiber scheduling delay (time between becoming ready and running), per carrier.

### Live and remote collection

- `dovy profile <cpu|memory|locks|tasks> <pid> --for 30s` attaches to a running program by process id, records and detaches. The program needs no flag, no restart and no agent: the runtime listens on a local, owner-only control socket (20.6).
- The same requests work remotely through the diagnostics endpoint of 20.6 when it is enabled, authenticated with mutual TLS or a token, and through `dovy profile --remote <url>`.
- A program can drive its own profiler through `runtime.profile` (start, stop, dump, annotate the recording with spans), for example to record a single slow request.
- Continuous profiling: `otel.install(endpoint, serviceName, profiles = true)` sends the flight recorder's samples, waits and sampled allocations to a collector every interval, each once, so a fleet is profiled all the time at flight-recorder cost. The document is OTLP's `v1development` profiles in the JSON encoding, with the profiles `cpu`, `off_cpu` (the attribute `dovy.wait` says what was waited for) and `allocated_space`. Where the flight recorder is off, `exportProfiles` returns an error that says so, and `install` says it once in the log and exports the rest.

### From production profiles to faster builds

A recording from production is a valid optimization profile. `dovy build --release --pgo prod.dovyrec` (or several recordings, merged and weighted by sample count) uses it for inlining, block layout, hot and cold splitting, devirtualization of `dyn` and trait calls by observed type, loop unrolling and the choice of `@MultiVersion` variants. This is how an ahead-of-time compiler gets the adaptive optimization of a runtime that recompiles hot code: the program is optimized for what it actually did, offline and repeatably. Recordings keep their build id; `dovy build` maps them onto changed sources by function and line, and reports how much of the profile still matched.

### Formats and integration

- Recordings are `.dovyrec`, a documented, versioned format. `dovy profile export` converts them to **pprof**, **OTLP profiles**, the folded-stack text format, the Chrome trace event format and speedscope.
- `dovy profile` shows GPU kernel time beside CPU time and exports to the vendor profilers, as [27.7](27-performance.md#277-gpu-programming) states.
- The debug adapter (`dovy dap`) exposes the profilers to editors: start and stop a recording, show the flame graph, and annotate source lines with time and allocations. The language server shows the same annotations inline from the last recording.
- `dovy test --profile` and `dovy bench --profile` record while tests or benchmarks run, and a benchmark gate failure ([27.9](27-performance.md#279-benchmark-gates)) attaches the differential flame graph against the last passing run.
- WebAssembly: on `wasi`, the CPU profiler samples with the host's support where it exists and falls back to instrumented function entry; on `web`, recordings export to the browser's performance tools.

## 20.10 Runtime metrics and monitoring

A Java service gets its numbers from two places: the JVM measures itself (memory pools, garbage collection, threads, JIT) and a client library such as the Prometheus client or Micrometer publishes those numbers with the application's own; VisualVM and Java Flight Recorder then show and record them. Dovy has no virtual machine, so the same capabilities are split between the runtime, which is the only place the numbers can be measured, and packages, which decide where they go.

### What the runtime measures

The runtime keeps these counters in every build, release builds included, always on. Each is a per-carrier counter added together when read, so measuring costs no lock and no shared cache line; together they cost under 1% of a busy program's time.

| Area | Counters |
|---|---|
| Memory | Bytes and objects allocated (total and by size class), live bytes, bytes freed by reference counting and by the cycle collector, resident and virtual memory of the process, the allocator's own overhead, memory returned to the system |
| Cycle collector | Runs, objects examined and freed, time spent, the longest pause |
| Arenas and budgets | Live arenas and their bytes; the use and limit of each `memory.budget` ([10](10-memory.md)) |
| Tasks and fibers | Fibers created and finished, live fibers by state (running, ready, parked by wait kind), the longest current wait, stack bytes |
| Scheduler | Carrier threads, run-queue length per carrier, steals, preemptions, time spent in foreign calls and in blocking system calls |
| Locks and channels | Waits and time waited on locks, `Atomic` retry loops, channels and `sync` collections, by kind |
| I/O | Open files and sockets, bytes read and written, reactor wake-ups |
| Process | CPU time (user and system), start time, threads, context switches, page faults |
| Build | The Dovy version, the target, the build profile and the release backend, as an info metric |

`runtime.stats()` returns a snapshot of all of them as a value, for a program that reads its own state; the diagnostics endpoint of [20.6](#206-runtime-inspection) serves the same snapshot, and the flight recorder of 20.9 samples it once a second, so a recording carries the memory and scheduler curves next to its stacks.

### The `metrics` package: the Prometheus client

The `metrics` package is Dovy's equivalent of the Prometheus client library and of Micrometer. It is a package of the standard library, written in Dovy and linked only when imported: a program that does not import it pays nothing beyond the runtime's counters.

- **Instruments:** counters, gauges, histograms (fixed buckets and native exponential histograms), summaries with quantiles, and info and state-set metrics; labels; `@Timed`, `@Counted` ([24.8](24-conveniences.md#248-observability)); a registry per program or per test.
- **Runtime metrics:** `metrics.runtime()` registers a collector that reads `runtime.stats()` at each scrape and publishes it under Prometheus' names where one exists (`process_cpu_seconds_total`, `process_resident_memory_bytes`, `process_open_fds`, `process_start_time_seconds`) and under `dovy_` names otherwise (`dovy_memory_live_bytes`, `dovy_memory_allocated_bytes_total`, `dovy_cycle_collector_seconds_total`, `dovy_fibers{state}`, `dovy_scheduler_run_queue`, `dovy_foreign_call_seconds_total`, `dovy_lock_wait_seconds_total{kind}`, `dovy_build_info`). `Server(metrics = true)` registers it by default.
- **Formats:** the Prometheus text format, OpenMetrics with exemplars that carry the trace id of the request that produced a sample ([`trace`](24-conveniences.md#248-observability)), and the protobuf format; a scrape endpoint on the application's server or on its own port; the Pushgateway for batch jobs; OTLP metrics through the `otel` package.
- **Dashboards:** the package ships a Grafana dashboard for the runtime metrics and alert rules for the usual cases (memory growth, run-queue saturation, long cycle-collector pauses, blocked carriers).

### Works with Grafana and the usual monitoring tools

Everything a Dovy program measures leaves it in an open, standard format, so Grafana and the tools around it read it with no Dovy-specific plugin:

| What | Format | Read by |
|---|---|---|
| Metrics | Prometheus at `/metrics`, OpenMetrics, OTLP metrics | Prometheus, Grafana Mimir, Grafana Cloud, VictoriaMetrics, Datadog, New Relic |
| Logs | JSON lines on standard output, OTLP logs | Grafana Loki (through Alloy or Promtail), Elasticsearch, any OpenTelemetry collector |
| Traces | OTLP traces, `traceparent` propagation | Grafana Tempo, Jaeger, Zipkin, Honeycomb |
| Profiles | OTLP profiles, pprof | Grafana Pyroscope, Parca, `go tool pprof` |

- The shipped Grafana dashboard and alert rules import with one click; metric exemplars carry the trace id, so a slow point on a Grafana chart opens its trace in Tempo, and its logs in Loki.
- `[observability] otlp = "http://collector:4318"` in configuration sends metrics, logs, traces and profiles to one OpenTelemetry collector or straight to Grafana Cloud; each signal can also be turned on alone.
- `dovy monitor` is for one program, now, on a developer's screen; Grafana is for the fleet, over time. They read the same numbers.

### In tests

The same counters and profilers are available to tests: benchmarks with JMH's features, assertions on time, allocations, live memory and lock waits, and tests that record a profile and assert on it ([19.14](19-testing.md#1914-performance-and-profiling-tests)).

### `dovy monitor`: the live console

`dovy monitor <pid>` is Dovy's equivalent of VisualVM and JConsole. It attaches to a running program on the same machine through the runtime's diagnostics socket, with no flag, no restart and no agent, and shows, live:

- **Overview:** CPU, resident memory and live bytes over time, allocation rate, cycle-collector activity, carriers and run queues, open files and sockets;
- **Memory:** live bytes and objects by type, the largest allocation sites, a heap snapshot on request and the comparison of two;
- **Tasks:** fibers by state, the longest waits with their stacks, the task tree, a dump of every fiber's stack;
- **Profiler:** start and stop the CPU, memory, lock and task profilers of 20.9 and see the flame graph as it fills; save the recording as `.dovyrec`.

It runs as a terminal interface by default and as a local web page with `--web`. `dovy monitor --remote <url>` connects through the diagnostics endpoint of 20.6 when the program enables it, authenticated with mutual TLS or a token. `dovy monitor` with no process lists the Dovy programs running on the machine, as `jps` does.

**Status:** the `metrics` package's counters, gauges and histograms, `timed`, `counted`, `@Timed` and the Prometheus text format are done ([24.8](24-conveniences.md#248-observability)). The runtime's counters and `runtime.stats()` are done for the compiled runtime of both compilers: blocks and bytes allocated and freed by size class (counted by the allocator's inline paths in generated code too), the allocator's chunks, cycle-collector runs, candidates, objects freed, time and longest pause, fibers started, finished, ready and asleep and their stack bytes, carriers and their run queues, steals, switches, preemptions, blocking calls and their time, waits for `shared` locks and their time and condition waits, bytes read and written, reactor wake-ups, and the process's processor times, resident, virtual and peak memory, open files, threads, page faults and context switches (resident and virtual memory on Linux, macOS and Windows, threads on Linux and macOS), and the build's version and target; measured with and without them on `bench/general` (instructions under cachegrind, one carrier), they cost nothing measurable on `pipeline`, 0.3% to 0.5% on `append` and `words`, and 2% on `binary_trees`, which does little but allocate and free: the three instructions the inline allocator adds to each allocation and each free. Waits for a lock are timed out of line, so `channels` lost no time. Counted since 26 December too: the memory of large blocks returned to the system, foreign calls and their time, the retries of `Atomic` loops, waits and their time by kind (locks, channels, conditions, tasks), and the build's profile and backend. There is no counter of arenas, which the runtime does not have. `metrics.runtime()` publishes these counters under Prometheus' standard `process_*` names (`process_cpu_seconds_total`, `process_resident_memory_bytes`, `process_virtual_memory_bytes`, `process_start_time_seconds`, `process_open_fds`) and `dovy_*` names for the rest (`dovy_memory_allocated_blocks_total`, `dovy_memory_class_allocated_blocks_total{size}`, `dovy_memory_budget_used_bytes{budget}`, `dovy_cycle_collector_longest_pause_seconds`, `dovy_scheduler_run_queue{carrier}`, `dovy_lock_wait_seconds_total`, `dovy_io_read_bytes_total`, `dovy_wait_seconds_total{kind}`, `dovy_foreign_call_seconds_total`, `dovy_build_info{version,target,profile,backend}` and the others), and `Server(metrics = true)` registers it and serves `/metrics`; `tools/monitoring/` holds a Grafana dashboard and Prometheus alert rules over those names. OpenMetrics with exemplars taken from the current span, summaries with quantiles, native histograms, info metrics, the protobuf format, the Pushgateway (`metrics.push`) and all of them through `otel` are done (`run/metrics_formats`); `/metrics` picks the format from the request's `Accept`. `dovy monitor` lists the running programs and shows one live, in the terminal (a letter and Enter choose the view) or with `--web` as a page of this machine: the overview, the heap by type and by what holds it with two snapshots compared, the tree of tasks with each one's stack, and the profilers of [20.9](#209-profiling), whose flame graph fills while they record and which are saved as `.dovyrec`. The page listens on 127.0.0.1 only, answers no other site, and takes a snapshot or starts a profile only for a page of its own. State-set metrics, a scrape endpoint on a port of its own and the rest of the performance tests of 19.14 are left: roadmap Phase 7, step 7.3.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
