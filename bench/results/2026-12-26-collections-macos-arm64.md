# The missed targets of the collections and runtime suites, 26 December 2026

On an Apple Silicon Mac that was in use, not a gate machine: one program at a time, at a low priority, with the sizes of `bench/manifest.toml`, the best of 5 runs. The references are built with `cc -O3`. These figures say where the time goes; the gates stay to be run on quiet machines.

| Benchmark | Dovy | C | Ratio | On 15 December (Linux x64) | Target |
|---|---|---|---|---|---|
| json | 0.047 s | 0.087 s | 0.54x | 3.5x | 1.5x: met here |
| list | 0.123 s | 0.077 s | 1.59x | 1.20x | 1.1x: missed |
| map | 0.127 s | 0.379 s | 0.34x | 0.61x | 1.1x: met here |
| set | 0.146 s | 0.080 s | 1.83x | 1.96x | 1.1x: missed |
| concurrent-map | 0.104 s | 0.026 s | 3.97x | 16x | 1.3x of a plain `Map`: missed |

## Where the time goes

- **`List`** (20 million elements): reads by index (61 ms against 61) and iteration (2.5 ms against 2.2) are level with C. `add` took 42 ms against 17 and `removeLast` 24 ms against 2: C keeps the length in a register, where Dovy read the variable, the length and the room from memory at each step. They are now in registers too (below).
- **`Set`** (2 million additions): `add` 80 ms against 46, `contains` 61 against 28, `remove` 35 against 9, iteration level. A Dovy set keeps the order of insertion, so its index leads to a list of elements; the reference is a table with no order.
- **`ConcurrentMap`**: a read costs about 16 ns on 1,000 keys and 35 ns on 500,000, against 3 to 10 for a plain `Map`. The epoch that guards it costs under 1 ns, and loads without ordering in place of the ordered ones change nothing. What is left is the bins, whose length varies: the processor cannot predict where a search ends, and waits for memory before it starts the next one. Reaching the target takes another layout of the table.

## Changes of the day

| What | Before | After |
|---|---|---|
| `Set<Int>`, `remove`: the slot is looked for once instead of twice | 31 to 33 ms | 22 to 25 ms |
| `Set<Int>`: no `Bool` beside each element, peak memory of the program | 126 MB | 98 MB |
| `ConcurrentMap.get`, 1,000 keys, 2 million reads: 2 entries a bin on average instead of 8 | 31 ms | 22 ms |
| `ConcurrentMap.get`, 500,000 keys | 70 ms | 70 ms |
| `ConcurrentMap` of 500,000 keys, peak memory of the program | 63 MB | 71 MB |
| `List.add`, 20 million integers: the list and its length stay in registers | 41 ms | 25 ms |
| `List.removeLast`, the same list | 24 ms | 6 to 9 ms |
| The four phases of the `List` benchmark together, C at 82 ms | 125 ms | 88 ms |
| `ConcurrentMap` benchmark, 500,000 keys filled then read, best and median of 9 | 102 and 104 ms | 107 and 114 ms: slower |

The fewer entries a bin of `ConcurrentMap` are a gain for tables that fit in the cache and a loss of 4 to 10% for the large one of the benchmark.

## The benchmarks again after these changes

Whole programs, the best of 5 runs, in the same conditions; the C programs built with `-march=native` too.

| Benchmark | Dovy | C | Ratio | Target |
|---|---|---|---|---|
| json | 0.050 s | 0.090 s | 0.56x | 1.5x: met here |
| list | 0.093 s | 0.081 s | 1.14x (1.19x in a second run) | 1.1x: just missed |
| map | 0.147 s | 0.453 s | 0.32x | 1.1x: met here |
| set | 0.121 s | 0.080 s | 1.52x | 1.1x: missed |
| concurrent-map | 0.118 s | 0.027 s | 4.39x | 1.3x of a plain `Map`: missed |

`List` built by the compiler written in Dovy takes the same time, 0.093 s.
