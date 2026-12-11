# Performance

Dovy is compiled ahead of time to machine code, and its performance is checked continuously: every change to the compiler runs a benchmark suite against the same programs in other languages, C first, and a release is blocked by a missed target or a regression of more than 2%. This page is about making your own programs fast. The [benchmarks](https://dovy.cc/#benchmarks) show the measured results.

## Dev and release builds

| Build | Command | Backend | For |
|---|---|---|---|
| Dev | `dovy build`, `dovy run` | Cranelift | Fast compiles, full debug information |
| Release | `dovy build --release` | LLVM | Speed: inlining, vectorization, link-time optimization |

Always measure release builds: `dovy build --release app.dovy -o app` then `time ./app`.

## Tools for speed

| Option | What it does |
|---|---|
| `--cpu native` | Uses every instruction of this machine; `x86-64-v3`, `armv9`, `apple-m1` and others name a baseline for the machines you ship to |
| `--pgo record`, then `--pgo <dir>` | Profile-guided optimization: build a program that records a profile as it runs, then build with that profile |
| `--explain` | Writes, line by line, what the optimizer did (inlining, vectorization, unrolling) and why it did not |
| `--size-report` | Lists what the binary contains, by package and function, and what made each part reachable |
| `--timings` | Says how long each phase of the build took |

```text
dovy build --release --pgo record app.dovy      # the program writes its profile into app.pgo/
./app < typical-input.txt
dovy build --release --pgo app.pgo app.dovy
```

## Writing fast code

- **Values are cheap.** A `value` lives inline, with no allocation; `List`, `Map` and `Set` copy on write, so passing them costs nothing until one side changes them.
- **Reference counting is mostly removed.** The compiler cancels counts that do not change ownership, and moves values instead of copying them. A loop over a list borrows its elements.
- **Loops vectorize.** Plain loops over lists of numbers compile to SIMD instructions; `--explain` shows which did. For control, `Simd<T, N>` is portable SIMD on every target ([AI and numbers](13-ai-and-numbers.md)).
- **Pipelines fuse.** `xs.filter { }.map { }.sum()` runs as one loop, without lists in between.
- **Parallelism is one call away.** `parMap` uses every core, and fibers make waiting free ([Concurrency](09-concurrency.md)).
- **No pauses.** There is no garbage collector, so latency does not jump when memory fills.

## Memory

`DOVY_CHECK_LEAKS=1` makes a program report anything still allocated at exit. Memory budgets (`memory.Budget`) cap what a part of a program may hold, such as a cache or a query, and refuse to grow past it. The [memory model](02-memory-model.md) explains how memory is managed.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
