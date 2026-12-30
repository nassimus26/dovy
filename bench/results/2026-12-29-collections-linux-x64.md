# Collections and context switches, 29 December 2026

On a Linux x86-64 cloud machine with 4 shared cores: nothing else running, the programs taking turns, with the sizes of `bench/manifest.toml`. Best run of each, of 21 (`map` 11, `hashmap` 9). "Before" is 0.5.5. The references are built with `cc -O3 -march=native`. The speed of this machine changes by up to a third from one minute to the next, so ratios carry an error of about 0.1; it is not a gate machine.

| Benchmark | C | Before | After | Ratio before | Ratio after | Target |
|---|---|---|---|---|---|---|
| list | 0.259 s | 0.311 s | 0.302 s | 1.20x | 1.17x, then 1.00x (below) | 1.1x: met |
| set | 0.206 s | 0.327 s | 0.268 s | 1.59x | 1.30x | 1.1x: missed |
| map | 1.000 s | 0.584 s | 0.584 s | 0.58x | 0.58x | 1.1x: met |
| hashmap | 0.377 s | 0.516 s | 0.443 s | 1.37x | 1.18x | 1.5x for one benchmark: met |
| switch | 0.331 s | 0.478 s | 0.393 s | 1.42x | 1.19x | 1.5x: met; 50 ns a switch, see below |

On an Apple Silicon Mac of GitHub's, `list` takes 1.02 times the time of C and `set` 1.40 times.

`list` was then level with C: 0.237 s against 0.238 s, best of 15, the C program built with clang and the flags of `bench/manifest.toml`; medians 0.296 and 0.273 s. Adding, iterating and removing had been level before. The difference was in the arithmetic that computes the index, `j = (j + 7919) % SIZE`: a remainder looks at the sign of its left operand, and the compiler knows that this one is never negative. It now says so to LLVM in a form that is kept.

The references of this table are built with GCC. The gate (`bench-gate`) builds them with Clang, whose programs are faster here, and gives, for the compiler with the change above: `list` 0.99x, `set` 1.44x, `map` 0.57x, `hashmap` 1.33x, `switch` 1.21x. Both C compilers side by side, best and median of 41: `set` 235 and 302 ms against 184 and 218 with GCC (1.28x, 1.38x) and 160 and 200 with Clang (1.47x, 1.51x); 0.5.5 takes 286 and 409. `list` 204 and 234 ms against 191 and 220 with Clang (1.07x, 1.06x).

Through `bench/gate.sh`, all 46 benchmarks against 0.5.5: three were slower, and two changes followed.

- `interpreter` 13% and `regex` 7%: the build was split into other parts, which moved their code. `interpreter` takes 574 ms where its busiest function starts on a multiple of 64 bytes and 645 ms 48 bytes after one. Release builds for x86-64 now start each function on such a multiple, for 1% more machine code. After it, best and median of 50: `interpreter` 584 and 595 ms against 572 and 584 (2% more), `regex` 493 and 502 against 467 and 481 (4 to 5% more; 0.5.5 itself takes 479 to 502 ms by the number of parts, and the processor time differs by 1%).
- `tls-handshake` 5%: each program asked the system for its barrier (`membarrier`) at the start, after which each thread that wakes costs more. Only a program that uses the lock-free collections asks now. After it, best and median of 50: 375 and 418 ms against 370 and 434.

On the joined 0.6.0 (30 December, `3f5287c36`), default builds, median of 40 runs of each in turn, against 0.5.5:

| Program | This machine | GitHub's Linux (AMD EPYC 9V45) |
|---|---|---|
| `interpreter` | 581 against 573 ms, 1.4% more | 394 against 389 ms, 1.3% more |
| `regex` | 501 against 475 ms, 5.5% more | 365 against 354 ms, 3.1% more |
| `tls-handshake` | 423 against 410 ms, 3% more | 292 against 287 ms, 1.7% more |

Built in 1, 2 or 8 parts, `regex` takes 488 to 505 ms with 0.5.5 and 485 to 500 with 0.6.0: the parts of 0.5.5's default build happened to suit it.

## `ConcurrentMap` against `Map`

`get` with no contention, nanoseconds a read; the target is 1.3 times a plain `Map`.

| Keys | `Map` | `ConcurrentMap` before | after | Ratio after |
|---|---|---|---|---|
| 1,000 | 4.7 | 18.5 | 4.7 | 1.0x: met |
| 20,000 | 5.0 | 25.5 | 5.7 | 1.1x: met |
| 500,000 | 15.8 | 93.5 | 17.2 | 1.1x: met |

Four tasks at once, millions of operations a second, before and after: 19 and 125 when all read, 11 and 84 when one in twenty writes, 10 and 21 when one in two does.

## `Set` against Rust

The same program with Rust's sets, on the same machine while it was in use, when Dovy took 0.181 to 0.185 s and C 0.156 s: `hashbrown` with its own hash 0.147 to 0.150 s, with `ahash` 0.158 to 0.169 s, the standard library's `HashSet` 0.320 to 0.368 s, and `IndexSet`, which keeps the order of insertion as Dovy's does, 0.335 to 0.370 s.

What is left between Dovy and C in `set`, by phase, in milliseconds of a typical run: adding 150 against 110, searching 95 against 62, removing 70 to 100 against 22. Removing marks the element's place in the list that keeps the order as well as in the index, and checks at each step that the buffers are the set's own; so fewer of its memory reads overlap. A table at most half full, as the reference's, in place of three quarters does not change the total.

## Context switches

`switch` makes a million round trips of a number between two tasks over channels, so two million switches with their channel operations, about 200 ns each. Median times on this machine: C's `swapcontext`, with no scheduler and no channel, 332 to 350 ms; Dovy 439 to 450 ms before and 389 to 410 ms after; Go, with its channels, 385 to 489 ms. The target of 50 ns for a switch alone is not shown met: this program does not time one alone.

A pair of tasks no longer stays on two threads. One run in fifteen used to, and took ten times as long.

## What was changed

- `Set<Int>` and `Map<Int, V>` find a whole number in the index alone, and consecutive numbers lie evenly in it.
- `ConcurrentMap` keeps its keys, values and marks in tables beside each other in place of bins, and reading enters an epoch without a barrier.
- A switch reads the clock once less, and a worker that has nothing to run sleeps on its own stack, not on that of a parked task.
