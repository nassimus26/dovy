# 20. Debugging and observability

[Back to the index](../SPEC.md)

Debugging support from the first release is a **Locked** requirement. The details are **Locked** as well.

## 20.1 Debug information

- Both backends emit DWARF, so `lldb` and `gdb` work on Dovy binaries directly. Windows builds emit PDB.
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

## 20.3 Fibers in the debugger

With thousands of fibers, a list of OS threads is useless. The debugger works in terms of tasks:

- The task tree: each task, its parent, its children and its state (running, waiting on I/O, waiting on a lock, waiting on a channel, cancelled).
- The stack of any fiber, running or parked.
- For a waiting fiber, what it waits for and who holds it.
- The **logical stack**: the chain of `async` calls that led here, across fibers, so a failure in a child task shows where the task was started.
- Stepping stays on the current fiber. Other fibers keep running or are held, as chosen.
- Deadlock detection: when every fiber in a scope is waiting, the debugger and the runtime report the cycle of locks and channels.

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

## 20.6 Runtime inspection

A running program can expose a local diagnostics endpoint (off by default):

| Query | Shows |
|---|---|
| Tasks | Count by state, the longest waits, the task tree |
| Memory | Live bytes by type, allocation rate, cycle-collector activity |
| Scheduler | Carrier threads, run-queue length, time spent in foreign calls |
| Dump | The stack of every fiber, written to a file |

`SIGQUIT` (or the platform equivalent) prints every fiber's stack.

## 20.7 Post-mortem

A crash writes a core file that `lldb`, `gdb` and `dovy dap` can open with the same views: fibers, readable values and logical stacks. `dovy debug core <file>` opens it directly.

## 20.8 Sanitizers

Dev builds accept `--sanitize address`, `--sanitize thread` and `--sanitize leak`. Safe Dovy code cannot trigger them; they exist to find errors in `unsafe` blocks and in foreign code.
