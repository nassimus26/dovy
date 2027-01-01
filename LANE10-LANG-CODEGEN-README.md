# Lane 10: the code the compiler generates

Branch `lane10-lang-codegen`, on top of `lane3-list-values` (724288688). Base of every "before": `perf-base` (5e66db811).

## The target

| Geometric mean of new over old | Figure | Target |
|---|---|---|
| Instructions, 68 program forms | **0.9988** | 0.88 |
| Wall time | not measured | 0.88 |

**The target is not reached, and this lane repaired nothing.** The owner ended it during the survey. No compiler file differs from `lane3-list-values`: the 0.9988 is that lane's work, nearly all of it in `cd` (0.844).

## What is done

- Both compilers' programs (`perf-base` and this branch) and the C ones were built and counted with callgrind: the table at the end.
- The machine code of the hot loops was read for about a dozen of the programs. The classes below come from that.

## The classes seen so far

This is not the table the lane was asked for: the cost of each class summed over all programs was not computed, and most programs were not read. The reasons are readings of the code, not measured by a repair.

| Class | Seen in | State |
|---|---|---|
| The test that a list has one holder, and its count, read again at each turn | `simd-clamp`, `list`, first loop of `stencil` | Open. One suspected cause: the holder count is read with `load atomic monotonic`, which LLVM does not move out of a loop |
| "Are 8 elements left?" asked for each list at each turn of a loop over vectors, which also keeps LLVM from unrolling it | `simd-dot` (5.4 times C), `simd-clamp` | Open. C has one loop for whole vectors and one for the rest |
| A sum or product that is never negative, not known as such: a division by 2 takes two more instructions | `spectral-norm` | Open. `non_negative` in `dovy_codegen_llvm` does not cover parameters, `&` or shifts |
| The entry of a small recursive function: frame pointer, stack test, test for an empty list | `binary-trees+` | Not examined further |
| Overflow checks in a sum | `int-sum` (2.8 times C), `pipeline` | A choice of Dovy: a sum too large stops the program. The loop is still vectorized |
| No fused multiply and add | `dot`, `simd-dot` | A choice of Dovy: two roundings, the same result on every machine. C is built here with fusing on |

`nbody` (1.57 times C) has no check left in its hot loop. Its bodies are objects reached through a list.

## What did not finish

- **An experiment, stopped with no result:** the holder count read as `unordered` in place of `monotonic`, tried on every program by rewriting the IR. The idea: only the holder of a list's one reference can add a second, so an earlier read of 1 should stay true until that thread changes it. This was not proved, and must be checked for weak references and for Arm before use.
- Hot loops not read: `fft+`, `matmul+`, `hashmap`, `knucleotide`, `set`, `format+`, `append+`, `raytracer`, `interpreter`, `graph`, `mapreduce`, `cd` and the text programs.
- No wall times, no Rust counts, no repair in either compiler.

## Tests

None were run: there is no change to test. In the 68 forms counted, the output is the same with both compilers.

## Where to go on

1. Finish that experiment; if the total falls, prove it and write it in both compilers (`crates/dovy_codegen_llvm/src/lib.rs`, `compiler/src/codegen/llvm.dovy`).
2. Split loops over partial vectors into whole vectors and a rest.
3. Tell LLVM of more values that are never negative.

A way to try ideas without rebuilding the compiler: `DOVY_CLANG` can name a script that rewrites the IR or adds LLVM options, with `DOVY_CACHE=0`. Give each program a folder of its own when building several at once: builds into one folder share `.dovy-build` and overwrite each other's objects.

## Instructions, every program

Millions, callgrind, at sizes reduced so that C takes about 0.05 s; x86-64-v3, clang 18.1.3. A `+` marks the best form of a program (`best.dovy`). Programs with several threads vary a little from run to run. `tasks` is left out: valgrind stopped on it at the first size, and it was not counted again with both compilers at a smaller one.

| Program | perf-base (M) | This branch (M) | New / old | C (M) | This branch / C |
|---|---|---|---|---|---|
| nbody | 322.5 | 322.5 | 1.000 | 206.0 | 1.57 |
| nbody+ | 87.6 | 87.5 | 1.000 | 70.2 | 1.25 |
| spectral-norm | 365.8 | 365.8 | 1.000 | 244.6 | 1.50 |
| spectral-norm+ | 129.5 | 129.5 | 1.000 | 132.3 | 0.98 |
| binary-trees | 327.4 | 327.6 | 1.001 | 733.9 | 0.45 |
| binary-trees+ | 280.7 | 280.7 | 1.000 | 132.7 | 2.12 |
| dot | 96.0 | 96.0 | 1.000 | 64.3 | 1.49 |
| dot+ | 21.6 | 21.6 | 1.001 | 18.7 | 1.16 |
| fft | 366.0 | 366.0 | 1.000 | 351.8 | 1.04 |
| fft+ | 421.8 | 421.9 | 1.000 | 174.2 | 2.42 |
| montecarlo | 108.9 | 108.9 | 1.000 | 108.9 | 1.00 |
| simd-dot | 232.5 | 232.5 | 1.000 | 43.2 | 5.38 |
| simd-dot+ | 54.8 | 54.8 | 1.000 | 43.5 | 1.26 |
| quantized-dot | 124.2 | 124.2 | 1.000 | 123.7 | 1.00 |
| quantized-dot+ | 126.9 | 126.9 | 1.000 | 123.7 | 1.03 |
| simd-clamp | 231.8 | 231.8 | 1.000 | 122.3 | 1.89 |
| hashmap | 81.1 | 82.0 | 1.012 | 50.8 | 1.61 |
| hashmap+ | 70.9 | 72.5 | 1.023 | 25.3 | 2.86 |
| words | 188.9 | 190.0 | 1.006 | 232.5 | 0.82 |
| regex | 63.9 | 63.9 | 1.001 | 303.8 | 0.21 |
| fannkuch | 119.6 | 119.6 | 1.000 | 99.7 | 1.20 |
| levenshtein | 271.5 | 270.7 | 0.997 | 184.1 | 1.47 |
| levenshtein+ | 74.3 | 74.3 | 1.000 | 44.4 | 1.67 |
| matmul | 150.2 | 150.2 | 1.000 | 132.6 | 1.13 |
| matmul+ | 119.3 | 119.3 | 1.000 | 69.5 | 1.72 |
| stencil | 131.1 | 131.1 | 1.000 | 105.6 | 1.24 |
| format | 481.1 | 485.0 | 1.008 | 507.6 | 0.96 |
| format+ | 227.8 | 229.6 | 1.008 | 78.6 | 2.92 |
| append | 213.3 | 215.8 | 1.012 | 329.7 | 0.65 |
| append+ | 142.9 | 143.9 | 1.007 | 51.5 | 2.79 |
| sort | 55.9 | 55.9 | 1.000 | 132.6 | 0.42 |
| dispatch | 59.7 | 59.7 | 1.000 | 102.0 | 0.58 |
| dispatch+ | 41.9 | 41.9 | 1.000 | 39.6 | 1.06 |
| pipeline | 125.7 | 125.7 | 1.000 | 65.8 | 1.91 |
| channels | 18.2 | 17.4 | 0.959 | 14.9 | 1.17 |
| knucleotide | 215.4 | 215.5 | 1.001 | 111.1 | 1.94 |
| knucleotide+ | 176.4 | 176.3 | 1.000 | 56.1 | 3.15 |
| saxpy | 84.7 | 84.7 | 1.000 | 69.0 | 1.23 |
| int-sum | 208.1 | 208.1 | 1.000 | 74.8 | 2.78 |
| interpreter | 281.2 | 281.2 | 1.000 | 259.6 | 1.08 |
| raytracer | 330.2 | 330.3 | 1.000 | 289.4 | 1.14 |
| logs | 275.9 | 278.9 | 1.011 | 310.9 | 0.90 |
| logs+ | 154.4 | 154.5 | 1.000 | 89.3 | 1.73 |
| json | 157.7 | 158.4 | 1.004 | 151.7 | 1.04 |
| json+ | 125.3 | 125.2 | 1.000 | 62.4 | 2.01 |
| graph | 112.0 | 111.4 | 0.995 | 64.1 | 1.74 |
| mapreduce | 803.6 | 808.0 | 1.005 | 548.0 | 1.47 |
| inventory | 188.8 | 188.9 | 1.001 | 194.3 | 0.97 |
| inventory+ | 196.9 | 197.2 | 1.002 | 111.6 | 1.77 |
| matmul_while | 150.2 | 150.2 | 1.000 | 132.6 | 1.13 |
| matmul_helper | 150.2 | 150.2 | 1.000 | 132.6 | 1.13 |
| matmul_value | 146.1 | 146.1 | 1.000 | 132.6 | 1.10 |
| matmul_fiber | 155.3 | 155.3 | 1.000 | 132.6 | 1.17 |
| spawn | 22.5 | 23.4 | 1.041 | 12.4 | 1.88 |
| switch | 101.6 | 101.8 | 1.001 | 7.4 | 13.70 |
| json-std | 149.9 | 149.9 | 1.000 | 303.8 | 0.49 |
| tls-handshake | 443.0 | 442.9 | 1.000 | 51.5 | 8.61 |
| list | 161.0 | 161.0 | 1.000 | 92.6 | 1.74 |
| map | 108.0 | 108.5 | 1.004 | 186.6 | 0.58 |
| set | 164.6 | 163.6 | 0.994 | 74.4 | 2.20 |
| seq | 662.7 | 662.7 | 1.000 | 741.8 | 0.89 |
| concurrent-map | 315.2 | 314.9 | 0.999 | 79.2 | 3.98 |
| parcels | 473.2 | 470.2 | 0.994 | 190.6 | 2.47 |
| richards | 1245.8 | 1245.8 | 1.000 | 262.5 | 4.75 |
| richards+ | 1004.5 | 1004.5 | 1.000 | 262.5 | 3.83 |
| deltablue | 808.1 | 808.8 | 1.001 | 292.6 | 2.76 |
| havlak | 496.2 | 498.0 | 1.003 | 278.1 | 1.79 |
| cd | 494.9 | 417.9 | 0.844 | 245.7 | 1.70 |

Total: 16,499 to 16,441 million. Geometric mean of the ratios: 0.9988.
