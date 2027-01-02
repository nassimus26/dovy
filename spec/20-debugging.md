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

**Status:** done on macOS, Linux and Windows (x86-64 and Arm64), for both compilers, without a flag. On macOS and Linux the endpoint does not exist until a tool attaches: `dovy monitor PID` leaves the file `/tmp/dovy-UID/PID.attach` and sends `SIGURG`, which a program that does not expect it ignores; the runtime then listens on `/tmp/dovy-UID/PID.sock`, in a directory only the user can open. Windows has no such signal: there the program listens on `%LOCALAPPDATA%\dovy\run\PID.sock` from a tenth of a second after its start, so a program that ends sooner never does. The endpoint answers the counters, the stack of every fiber (running ones included), the tree of tasks (`dovy monitor PID --tasks`: each fiber under the one that started it, and those that do the same on one line), the live memory by type (`--memory`) and the profilers of 20.9. `SIGQUIT` prints the stacks on standard error, unless the program or a library handles that signal; Windows has no equivalent, and `dovy monitor PID --stacks` prints them. `DOVY_DIAGNOSTICS=off` leaves both signals alone and opens nothing. `[profile] monitor = false` in `dovy.toml` builds the program without the endpoint, the profilers and the flight recorder of 20.9, which makes it 55 to 75 KB smaller: it runs as with `DOVY_DIAGNOSTICS=off`, `dovy monitor` and `dovy profile` say that it does not answer, and the counters of 20.10 stay.

**Over the network**, the program opens the endpoint itself, with the package `diagnostics`: `diagnostics.serve(port = 9370, token = ..., tls = ...)` in a task of its own, or `bind`, whose `Endpoint` says its port and closes. It refuses to open without a token of at least 16 bytes or `tls` with `clients` (who signs the certificates let in), and without `tls` it listens to its own machine only. A request is the body of `POST /ask`, the token is in `Authorization: Bearer`, and the answer is the one the socket gives. A recording that no tool asks about for 30 seconds ends. `dovy monitor --remote URL` and `dovy profile KIND --remote URL` read the token from `--token-file` or `DOVY_MONITOR_TOKEN`, trust the authority of `--ca`, show the certificate of `--cert` and `--key`, and take `http://` for their own machine only (`a_program_of_another_machine_is_read_with_a_token_or_a_certificate`).

## 20.7 Post-mortem

A crash writes a core file that `lldb`, `gdb` and `dovy dap` can open with the same views: fibers, readable values and logical stacks. `dovy debug core <file>` opens it directly.

## 20.8 Sanitizers

Dev builds accept `--sanitize address`, `--sanitize thread` and `--sanitize leak`. Safe Dovy code cannot trigger them; they exist to find errors in `unsafe` blocks and in foreign code.

## 20.9 Profiling

**Status:** in progress, roadmap step 7.3. Done on macOS, Linux and Windows, for both compilers, attached to a running dev or release program by its process id (`dovy_cli`'s `monitor` test):

- `dovy profile cpu PID [--for 30s] [--hz 99]`: samples of the running fibers, the inlined functions expanded and the runtime's and C's functions named, as tables of functions and lines, a flame graph and a `.dovyrec` file; `show`, `diff`, and `export` to HTML, folded stacks, pprof, speedscope and OTLP profiles, of every kind of recording; and of what the flight recorder kept, to the Chrome trace event format, which Perfetto draws along the time: spans, waits, runs of the cycle collector, memory and fibers.
- `dovy profile cpu PID --wall`: the same and where the other fibers wait, in one recording: each look at the waiting fibers stands for the samples since the one before, and the looks take at most a twentieth of the time.
- `dovy profile heap PID [--for 30s]`: every live block by what holds it, from a copy of the program's memory that stops it for an instant only (`fork` on macOS and Linux, a snapshot of the process on Windows): its type, how many, their bytes, and the path of objects and variables that keeps them alive. With `--for`, also where what was made meanwhile was allocated. `dovy profile diff` compares two.
- The processor's counters over a CPU recording, in its tables, its page and its JSON summary, and on Linux `dovy profile cpu --event cache-misses` (or `branch-misses`, `instructions`, `cycles`, `page-faults`): the counter interrupts the thread that reached it, `--hz` times a second, and each stack weighs the events it stands for. What the system does not tell is said with its reason. Linux counts the program's own work, without the system's; macOS counts both, and Windows tells the cycles alone.
- The stack of a task goes on with the one of the fiber that started it, and so on up to `main`, while those wait: the work of a request counts for the request. Finding them takes at most a twentieth of the time, so with very many fibers some samples end at the task.
- The kind of code in a CPU recording: Dovy's, the runtime, reference counting, allocating and freeing, the cycle collector, native code and the system, by the innermost function.
- The spans of the program (`trace.span`, `@Traced`) in a CPU recording and in the flight recorder: how many, how long, and where they were opened.
- Cycles that only the collector could free, in `dovy profile memory`: the types of the objects that hold each other, how many such cycles, and where one was made. `DOVY_CHECK_CYCLES=1` has a program say the same when it ends.
- `dovy profile show FILE --source DIR`: the source files with what each line weighs, itself and with what it calls.
- `perf.startProfile()` and `stop()`, `perf.profile { }` and `perf.dumpFlightRecorder(path)`: a program records itself.
- `dovy profile locks PID`: waits for locks, channels, conditions, tasks and calls to C, with their count, time and stack. A wait counts when it ends, and a wait for a lock that has not ended counts for the time it has lasted, so a fiber that never gets the lock shows. `carrier` is the time a ready fiber waited until a carrier ran it. The fibers that held a lock are listed apart, by where they let it go, with the time they kept the first fiber of its queue waiting.
- `dovy profile wall PID [--hz 10]`: wall-clock time, off the processor too: the stack of every fiber at each look, with what a parked one waits for as its innermost frame. A look reads every stack, so it is taken ten times a second unless asked otherwise.
- `dovy profile memory PID [--all]`: allocations by site, one for each 512 KiB or every one, and what of them is still live, by type and by site. Its recording is kept beside the page; `dovy profile diff` compares two, by type and by site: what one recording saw allocated and not freed, not the whole heap.
- `dovy profile KIND [options] -- PROGRAM [ARGUMENTS]`, for each of the four kinds: starts a built program and records it from before its `main` until it ends. The tool sets `DOVY_PROFILED=1`; the runtime removes the variable, opens its socket at once and holds `main` until the tool is ready, 10 seconds at most. When the program returns, exits, or gets `SIGINT`, `SIGTERM` or `SIGHUP`, it stays until its recording is read, so one that only computes, or ends at once, is recorded too; `kill -9` loses the recording. With `--for` the program goes on alone after that time. The exit status is the program's, or 128 and the signal's number. `--quiet` prints no tables.
- `dovy profile export FILE --format json -o -`: a recording worked out for an editor or a script, as `version`, `kind`, `build` (the profile, the backend and Dovy's version), a `summary` in words, `compared`, `empty`, `nanos`, `samples`, `lost`, `hz` and `graphs`. A graph has its `name`, its `unit` (`nanoseconds` or `bytes`: a sample is given as the time it stands for), its `total`, and two views, `all` and `own` (the project's frames alone, a caller taking over what the library did for it). A view holds the `calls` of the call tree, each after the one that made it, whose number is its `parent`, the `functions` and the `lines`; each has its `name`, `place`, `origin` (`project`, `library` or `native`), `own` and `total`. `--against OTHER` adds to each function and line its share in another recording of the same kind, `before`, in percent, and puts the largest change first. `--format html` is a page of its own with the same: the flame graph, the call tree, the functions and the lines. Recordings of locks are kept in a `.dovyrec` beside the page, so `show`, `diff` and `export` read every kind.
- Run with Profiling in the plugin for IntelliJ IDEA and Android Studio and in the extension for VS Code, for programs and tests: the call tree with the time of each call, the flame graph, the functions and the lines. A click on a row shows where its function is declared, or the line, beside the recording; the library's sources come from `dovy lsp --source NAME` (`<prelude>`, `<std>/json/json.dovy`), which prints the file where go to definition shows them.
- The flight recorder, on in every program that waits or has other fibers: stacks at 20 Hz while the program runs, and less and less often, down to once a second, while it only waits; waits of 1 ms or more (at most 1,000 a second), the stack of one allocation for each 512 KiB or more allocated between two looks (it finds the places that allocate; their shares also follow the time spent there, so `dovy profile memory` is what measures them), runs of the cycle collector, live memory and fibers each second, in a ring of 2 MiB. `dovy profile dump PID` reads it, and a program that ran for 10 seconds or more writes it to `/tmp/dovy-UID/PID.dovyrec` (on Windows beside its socket) when it ends with an uncaught failure, a stack overflow or a memory fault. `DOVY_FLIGHT_RECORDER=off` turns it off. On `channels` with 20 million items, one carrier, its cost was within the noise of the measuring machine (about 1% of processor time).

The profilers in the debugger: `dovy dap` starts and stops a recording of the program it debugs, launched or attached to, without the time it is stopped; VS Code and the IntelliJ plugin have buttons for it, and `dovy lsp` shows the last recording at the ends of the lines. Both compilers. Tested on macOS; not yet on Linux and Windows. What is left is item 12 of the roadmap's step 7.3. What the Java tools have and Dovy does otherwise, or not, is [at the end of this section](#beside-the-tools-of-java).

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

The recording is written to a `.dovyrec` file on demand (`dovy profile dump <pid>`, the diagnostics endpoint of 20.6, or `perf.dumpFlightRecorder(path)`), on an uncaught failure, and on a crash signal, where it is written next to the core file. `DOVY_FLIGHT_RECORDER=off` turns it off for a run, and `[profile] flight-recorder = false` in `dovy.toml` for a program; the size of the buffers and the rates are configurable there too:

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
- **Retain cycles.** The cycle collector reports every cycle it frees, by the types that form it and the stack that allocated it, so a leak that only the collector catches is visible and can be fixed with a `weak` field. `DOVY_CHECK_CYCLES=1` makes each such cycle a line on standard error at exit, in any build.
- Leaks: objects still live at exit, with their allocating stacks (`DOVY_CHECK_LEAKS=list`).
- Heap snapshots (`dovy profile heap <pid>`), and the comparison of two snapshots by type and by site.

### Lock and contention profiler

`dovy profile locks` records every lock, `Atomic` retry loop, channel and `sync` collection ([28.4](28-collections-and-streams.md#284-thread-safe-collections)) that made a fiber wait: the waiter's stack, the holder's stack, the wait time and the hold time. It reports the most contended locks, the longest holders, and fiber scheduling delay (time between becoming ready and running), per carrier.

### Live and remote collection

- `dovy profile <cpu|wall|memory|heap|locks> <pid> --for 30s` attaches to a running program by process id, records and detaches. The program needs no flag, no restart and no agent: the runtime listens on a local, owner-only control socket (a named pipe on Windows) that is created on first use. `dovy profile <kind> -- <program>` starts the program itself and records it from its start to its end.
- The same requests work remotely through the diagnostics endpoint of 20.6 when it is enabled, authenticated with mutual TLS or a token, and through `dovy profile --remote <url>`.
- A program can drive its own profiler through the `perf` package (`startProfile`, `stop`, `dumpFlightRecorder`) and annotate the recording with the spans of `trace`, for example to record a single slow request.
- Continuous profiling: `otel.install(endpoint, serviceName, profiles = true)` sends the flight recorder's samples, waits and sampled allocations to a collector every interval, each once, so a fleet is profiled all the time at flight-recorder cost. The document is OTLP's `v1development` profiles in the JSON encoding, with the profiles `cpu`, `off_cpu` (the attribute `dovy.wait` says what was waited for) and `allocated_space`.

### From production profiles to faster builds

A recording from production is a valid optimization profile. `dovy build --release --pgo prod.dovyrec` (or several recordings, merged and weighted by sample count) uses it for inlining, block layout, hot and cold splitting, devirtualization of `dyn` and trait calls by observed type, and loop unrolling; the choice of `@MultiVersion` variants follows when those exist. This is how an ahead-of-time compiler gets the adaptive optimization of a runtime that recompiles hot code: the program is optimized for what it actually did, offline and repeatably. Recordings keep their build id; `dovy build` maps them onto changed sources by function and line, and reports how much of the profile still matched.

How it is done, in both compilers:

- The stacks become LLVM's sample profile, one entry for each function whoever called it, since a recording does not say which frames were inlined. Time in C code and in the runtime counts for the Dovy line that called it. Samples of a fiber that waited are left out, and the flight recorder's files are accepted for their `cpu` samples. A recording of waits, memory or the heap is an error, as is one without samples.
- A function is found by its name and file, or, when the file moved, by the one file that has it. Its lines are moved by the one distance at which most of what was seen falls on lines with code again, and its calls on lines that call the same functions. A function edited in its middle therefore matches in part. The build prints `pgo: N% of the samples matched`, warns under 50%, and is an error when nothing matched.
- A line is not one place in the code. In a build that follows a recording, the debug information tells apart (by DWARF discriminators) a line's innermost loop, the code around it, its failure paths, which count as never run, and each function a call through a method table can reach. Stack traces are the same.
- A call through a method table is compared with its known targets by how often each was seen; where the table has more than four, LLVM compares with those that were seen most.
- Samples are time, not counts: a line that takes long looks as if it ran more often. `--pgo record` gives exact counts.

### Formats and integration

- Recordings are `.dovyrec`, a documented, versioned format. `dovy profile export` converts them to **pprof**, **OTLP profiles**, the folded-stack text format, speedscope, and JSON for editors; and what the flight recorder kept to the Chrome trace event format, since the other recordings hold no times.
- GPU kernel time beside CPU time, and the vendor profilers, are part of [27.7](27-performance.md#277-gpu-programming), not of this step.
- The debug adapter (`dovy dap`) exposes the profilers to editors: start and stop a recording, show the flame graph, and annotate source lines with time and allocations. The language server shows the same annotations inline from the last recording. Status: done for programs that are launched and attached to, tested on macOS; written for Windows and not tested there.
  - **Whether it can.** The response to `initialize` has `dovyProfileKinds`, a list of `cpu`, `wall`, `memory` and `locks`. An editor sends the requests below only when it is there: an older `dovy dap` gives them to `lldb-dap`, which ends at a request it does not know.
  - **`dovy/startProfile`** `{kind, hz?, path?}` starts `dovy-monitor` on the debugged process and answers `{kind, path, processId}` once it records. `kind` is `cpu` unless given; `path` is a new file in `target/profile` of the project in the session's `cwd`, or among the temporary files when there is no `dovy.toml` there.
  - **`dovy/stopProfile`** answers `{kind, path, recording, built?}`: the `.dovyrec` file, what `dovy profile export --format json` says of it, and when the program was built, in milliseconds since 1970.
  - **The event `dovy/profile`** `{state, kind, path, message?}` says `recording`, `ended` (the recording is complete; `dovy/stopProfile` gives it), or `lost` with why: the program ended before its recording was stopped.
  - **Stops.** The program answers its recorder only while it runs. Both requests are refused at once, with a message, while it is stopped; a recording that runs goes on through breakpoints and steps, and the time the program is stopped is left out of it. The debugger passes `SIGPROF` and `SIGURG`, which the recorder uses, without stopping. Not left out: the moments in which the debugger evaluates the condition of a breakpoint or writes a log point, and a stop ended from lldb's own console. It needs an `lldb` with Python, and a program built by the same release.
  - **Refused otherwise** with a plain message: no `dovy-monitor` beside `dovy`, a program built with `monitor = false`, a program that has ended, a recording that runs already. A program attached to that only computes in one fiber, and was not started with `DOVY_DIAGNOSTICS=start` (`dovy dap` sets it for what it launches), does not answer and is refused too, as for `dovy profile PID`.
  - **The language server** has two commands for `workspace/executeCommand`. `dovy.profile.annotate` `{path, built?, bases?}` reads a recording and answers `{lines, changed}`: how many lines have a note, and the files left out because they were written after the program was built (`built`, else the start of the recording). `bases` are directories that the recording's places may be relative to, beside those above the file. `dovy.profile.clear` shows none. Each note is an inlay hint at the end of its line, `62.0% · 1.24 s`, or with bytes for a memory recording: the line with what it calls, from the recording's first graph. A line edited since shows nothing, and the others move with their text.
- `dovy test --cpu-profile` and `dovy bench --cpu-profile` record while tests or benchmarks run. A benchmark that got slower is looked into with the recordings of both runs: `dovy profile export now.dovyrec --against before.dovyrec` draws the differential flame graph.
- WebAssembly has no profiler of Dovy's: a module cannot interrupt itself or look at its own stack. The host has one that does: the browser's performance tools, `wasmtime --profile`.

### Beside the tools of Java

What VisualVM, JFR with Mission Control, JMH and the Prometheus client give a Java developer, and what does it in Dovy:

| In Java | In Dovy |
|---|---|
| VisualVM, JConsole: graphs, threads, sampler, heap dump, of this machine or another | `dovy monitor PID`, `--web`, `--remote URL` |
| `jstack`, `jcmd Thread.print` | `dovy monitor PID --stacks`, `--tasks` |
| `jmap`, a heap dump and what retains an object | `dovy profile heap PID`, and `diff` of two |
| JFR: a recording always on, dumped on demand and at a crash; events of its own | The flight recorder, `dovy profile dump`; spans of `trace` |
| JFR: samples of methods, allocations, monitors, parks | `dovy profile cpu`, `memory`, `locks`, `wall` |
| JFR event streaming | `otel.install(profiles = true)`, `metrics` |
| async-profiler: counters of the processor, flame graphs, pprof files | `dovy profile cpu --event`, `export` |
| JMH: warm-up, forks, parameters, modes, `Blackhole`, `-prof gc`, `-prof perfnorm`, threads | `dovy bench`, `perf.measure`, `consume`, `measureFibers` ([19.14](19-testing.md#1914-performance-and-profiling-tests)) |
| The Prometheus client and Micrometer: counters, gauges, histograms, summaries, callbacks, the JVM's own, exemplars, push | The `metrics` package ([20.10](#2010-runtime-metrics-and-monitoring)) |

Left out, each for a reason:

- **JMX and MBeans:** changing a running program through its monitor. Dovy's monitor only reads; what may be changed is an endpoint of the program, with its own rights.
- **A button that runs the garbage collector, collector logs, class loading, compilation events:** there is no tracing collector to start or to tune, no class is loaded and nothing is compiled while a program runs. The cycle collector's runs are in the flight recorder and the metrics.
- **Events for each read of a file or a socket:** a server has thousands of idle connections that wait for their next request, and their waits would push what matters out of the recorder. `dovy profile cpu --wall` shows which fibers wait to read and where, and the metrics count the bytes.
- **Events for each exception:** Dovy has none to count. An error is a value, which `metrics.counted` and `@Counted` count, and a failure ends its task with its stack.
- **JMH's `perfasm`:** the instructions of a hot loop with their weights. `perf annotate` and Instruments read a Dovy program's symbols and lines.
- **Retains and releases by place:** counting them would slow the code that is measured. The CPU profile tells how much time they take in all, and `--explain` names those the compiler had to keep ([27](27-performance.md)).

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

- **Instruments:** counters, gauges, histograms (fixed buckets and native exponential histograms), summaries with quantiles, info and state-set metrics, and gauges and counters that a function gives when they are asked for (`gaugeRead`, `counterRead`); labels; `@Timed`, `@Counted` ([24.8](24-conveniences.md#248-observability)); a registry per program or per test.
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

**Status:** the `metrics` package's counters, gauges and histograms, `timed`, `counted`, `@Timed` and the Prometheus text format are done ([24.8](24-conveniences.md#248-observability)). The runtime's counters and `runtime.stats()` are done for the compiled runtime of both compilers: blocks and bytes allocated and freed by size class (counted by the allocator's inline paths in generated code too), the allocator's chunks, cycle-collector runs, candidates, objects freed, time and longest pause, fibers started, finished, ready and asleep and their stack bytes, carriers and their run queues, steals, switches, preemptions, blocking calls and their time, waits for `shared` locks and their time and condition waits, bytes read and written, reactor wake-ups, and the process's processor times, resident, virtual and peak memory, open files, threads, page faults and context switches (resident and virtual memory on Linux, macOS and Windows, threads on Linux and macOS), and the build's version and target; measured with and without them on `bench/general` (instructions under cachegrind, one carrier), they cost nothing measurable on `pipeline`, 0.3% to 0.5% on `append` and `words`, and 2% on `binary_trees`, which does little but allocate and free: the three instructions the inline allocator adds to each allocation and each free. Waits for a lock are timed out of line, so `channels` lost no time. Counted since 26 December too: the memory of large blocks returned to the system, foreign calls and their time, the retries of `Atomic` loops, waits and their time by kind (locks, channels, conditions, tasks), and the build's profile and backend. There is no counter of arenas, which the runtime does not have. `metrics.runtime()` publishes these counters under Prometheus' standard `process_*` names (`process_cpu_seconds_total`, `process_resident_memory_bytes`, `process_virtual_memory_bytes`, `process_start_time_seconds`, `process_open_fds`) and `dovy_*` names for the rest (`dovy_memory_allocated_blocks_total`, `dovy_memory_class_allocated_blocks_total{size}`, `dovy_memory_budget_used_bytes{budget}`, `dovy_cycle_collector_longest_pause_seconds`, `dovy_scheduler_run_queue{carrier}`, `dovy_lock_wait_seconds_total`, `dovy_io_read_bytes_total`, `dovy_wait_seconds_total{kind}`, `dovy_foreign_call_seconds_total`, `dovy_build_info{version,target,profile,backend}` and the others), and `Server(metrics = true)` registers it and serves `/metrics`; `tools/monitoring/` holds a Grafana dashboard and Prometheus alert rules over those names. OpenMetrics with exemplars taken from the current span, summaries with quantiles, native histograms, info metrics, the protobuf format, the Pushgateway (`metrics.push`) and all of them through `otel` are done (`run/metrics_formats`); `/metrics` picks the format from the request's `Accept`. `metrics.stateSet` says which of a few states something is in (`run/metrics_states`), `metrics.gaugeRead` and `counterRead` take a function that is asked at each scrape (`run/metrics_read`), and `http.serveMetrics(port)` serves `/metrics` on a port of its own. `tools/monitoring/check.sh` loads the dashboard and the alert rules into a real Grafana and Prometheus that read a Dovy program, asks every query of every panel, and sends the metrics and the profiles to a real OpenTelemetry collector. `dovy monitor` lists the running programs, and `dovy monitor PID` is the live console, in the terminal (a letter and Enter choose the view) or with `--web` as a page of this machine: the overview, the live memory by type with the change between two snapshots and what holds it, the tree of tasks, every stack, and the processor, wall, lock and allocation profilers with their graph as it fills, saved as `.dovyrec`. The profilers are those of [20.9](#209-profiling).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
