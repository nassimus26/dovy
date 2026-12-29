# 20. Short versions

## Intro

Find a bug with a debugger, a readable stack trace, or a profile of a program that is already running.

## 20.1

`lldb` and `gdb` work on a Dovy program directly. In a development build, every variable is visible and every line can hold a breakpoint. For a release build, add `debug = true`.

## 20.2

The debugger works in VS Code, IntelliJ and other editors. You can:

- stop at a line, on a condition, or when a failure happens;
- go step by step, over a call or into it;
- read and change variables, with lists, text and dates shown as you wrote them.

## 20.3

The debugger shows tasks, not OS threads: what each fiber does, what it waits for, and where it was started.

- See the stack of any fiber, even one that waits.
- When all the fibers wait for each other, the debugger names the locks and the channels.

## 20.5

- `dovy repl` runs what you type, one line at a time.
- `dovy run --watch` puts your changes into the running program each time you save.

## 20.6

A running program can answer questions about itself: its tasks, its memory, and what each fiber waits for. This is off by default.

## 20.7

After a crash, open the core file with `dovy debug core FILE`, and look at the fibers and the variables as in a live program.

## 20.9

`dovy profile` shows where a program spends its time and its memory:

| Command | Shows |
|---|---|
| `dovy profile cpu` | The functions that take the most time |
| `dovy profile memory` | Who allocates, and what stays in memory |
| `dovy profile locks` | Which locks make fibers wait |
| `dovy profile heap` | Every live object, and what keeps it in memory |
| `dovy profile tasks` | What each task does, under the task that started it |

## Flight recorder

Every program keeps a short history of what it just did, at a very low cost. When something goes wrong, you can look back at it.

## CPU profiler

`dovy profile cpu` looks at the program about a hundred times per second, and draws a flame graph: the wider a function, the more time it takes. `--wall` also counts the time spent waiting.

## Allocation and heap profiler

`dovy profile memory` shows which lines allocate the most, what is still in memory, and what keeps it there. It also names the cycles you can break with a `weak` field.

## Lock and contention profiler

`dovy profile locks` shows who waits, for how long, and who holds the lock.

## Live and remote collection

Look at a program that is already running, without restarting it: `dovy profile cpu PID --for 30s`. A program can also record itself, for example during one slow request.

## From production profiles to faster builds

A profile recorded in production can be given to the compiler, which then makes the most used code faster.

## Formats and integration

Recordings can be converted to pprof, OTLP, the Chrome trace format and speedscope, to open them in the tool you already use.

## 20.10

A Dovy program measures itself, and can publish these numbers next to your own, for Prometheus or Grafana.

## What the runtime measures

Memory in use, tasks running and waiting, time spent on locks, and calls to other languages. These counters are always on, and cost less than 1% of the time.

## The `metrics` package: the Prometheus client

Count things, measure durations, and publish them at `/metrics`:

- **Counter:** a number that only goes up, such as the requests received.
- **Gauge:** a number that goes up and down, such as the open connections.
- **Histogram:** how durations are spread.

`@Timed` and `@Counted` on a function do it for you.

## Works with Grafana and the usual monitoring tools

Dovy uses the common formats, so no plugin is needed:

| Data | Tools |
|---|---|
| Metrics | Prometheus, Grafana, Datadog |
| Logs | Loki, Elasticsearch |
| Traces | Tempo, Jaeger, Zipkin |
| Profiles | Pyroscope, Parca |

## `dovy monitor`: the live console

`dovy monitor PID` shows a running program live: its processor and memory use, its tasks, and the longest waits. Start a profile from there when you need one.
