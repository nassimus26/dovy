# Benchmark gates on programs built by the Dovy-written compiler, 2026-12-15

Shared cloud machine, 4 cores, Linux x86-64, not a quiet gate machine: times move by 10% and more between runs, so read the ratios, not the seconds. Both compilers are built from main 9e904f8f: `dovy` is the Rust-written compiler (`cargo build --release`), `dovyc` the Dovy-written compiler built by itself with `--release`. Each run is `dovy bench-gate` over the 37 programs of `bench/manifest.toml`, the second with `--compiler dovyc`; the C references are built and timed again in each run. The saved times are `2026-12-15-gate-linux-x64.json` and `2026-12-15-gate-dovyc-linux-x64.json`.

A program built by `dovyc` runs as fast as the same program built by `dovy`: the geometric mean of the two times' ratio over the 37 programs is 0.96 (`dovyc` over `dovy`), and the same programs meet and miss their targets with either compiler, but `simd-dot`, which is at the edge of its 1.05x target (1.04x and 1.07x). The misses are the programs', not a compiler's: `tasks` (about 70 times C's time), `graph`, `inventory` and `levenshtein` (about 2 times).

| program | suite | dovy s | ratio to C | dovyc s | ratio to C | dovyc / dovy | verdict with dovyc |
|---|---|---:|---:|---:|---:|---:|---|
| nbody | general | 0.2022 | 0.98x | 0.1993 | 0.99x | 0.99 | meets |
| spectral-norm | general | 0.1696 | 1.02x | 0.1699 | 1.00x | 1.00 | meets |
| binary-trees | general | 0.9341 | 0.81x | 0.9757 | 0.81x | 1.04 | meets |
| dot | numeric | 0.1359 | 0.89x | 0.1946 | 1.00x | 1.43 | meets |
| fft | numeric | 1.4209 | 0.97x | 1.3124 | 1.04x | 0.92 | meets |
| montecarlo | numeric | 0.5032 | 0.99x | 0.5052 | 1.01x | 1.00 | meets |
| simd-dot | simd | 0.0758 | 1.04x | 0.0672 | 1.07x | 0.89 | misses |
| quantized-dot | simd | 0.1782 | 0.94x | 0.1975 | 1.03x | 1.11 | meets |
| simd-clamp | simd | 0.0618 | 0.84x | 0.0472 | 0.79x | 0.76 | meets |
| hashmap | general | 0.5328 | 1.36x | 0.4576 | 1.12x | 0.86 | meets |
| words | general | 0.2097 | 1.20x | 0.1931 | 1.19x | 0.92 | meets |
| regex | general | 0.4722 | 0.48x | 0.4694 | 0.47x | 0.99 | meets |
| fannkuch | general | 0.1639 | 0.87x | 0.1664 | 0.87x | 1.02 | meets |
| levenshtein | general | 0.4319 | 1.86x | 0.4334 | 1.85x | 1.00 | misses |
| matmul | general | 0.2613 | 0.97x | 0.2075 | 0.94x | 0.79 | meets |
| stencil | general | 0.0684 | 1.03x | 0.0541 | 0.89x | 0.79 | meets |
| format | general | 0.1169 | 0.97x | 0.1170 | 0.96x | 1.00 | meets |
| append | general | 0.0894 | 1.02x | 0.0908 | 1.04x | 1.02 | meets |
| sort | general | 0.1407 | 0.35x | 0.1643 | 0.41x | 1.17 | meets |
| dispatch | general | 0.1965 | 0.91x | 0.2012 | 0.87x | 1.02 | meets |
| pipeline | general | 0.1803 | 1.31x | 0.1899 | 1.33x | 1.05 | meets |
| channels | general | 0.1775 | 0.13x | 0.1777 | 0.13x | 1.00 | meets |
| knucleotide | general | 0.5156 | 1.33x | 0.4753 | 1.21x | 0.92 | meets |
| saxpy | autovec | 0.0753 | 1.01x | 0.0650 | 1.01x | 0.86 | meets |
| int-sum | autovec | 0.1488 | 1.00x | 0.1520 | 1.04x | 1.02 | meets |
| interpreter | apps | 0.5965 | 0.92x | 0.5996 | 0.91x | 1.01 | meets |
| raytracer | apps | 0.5562 | 0.86x | 0.5625 | 0.85x | 1.01 | meets |
| logs | apps | 1.1114 | 1.17x | 1.2125 | 1.26x | 1.09 | meets |
| json | apps | 1.1542 | 1.12x | 1.1260 | 1.07x | 0.98 | meets |
| graph | apps | 5.3909 | 1.99x | 5.0198 | 2.30x | 0.93 | misses |
| tasks | apps | 38.9864 | 72.43x | 39.4320 | 67.43x | 1.01 | misses |
| mapreduce | apps | 0.4872 | 1.03x | 0.4862 | 1.03x | 1.00 | meets |
| inventory | apps | 5.2645 | 2.12x | 5.6951 | 2.13x | 1.08 | misses |
| matmul_while | forms | 0.1611 | 0.68x | 0.1562 | 0.96x | 0.97 | meets |
| matmul_helper | forms | 0.2540 | 0.98x | 0.1587 | 0.99x | 0.62 | meets |
| matmul_value | forms | 0.2315 | 0.88x | 0.1621 | 0.87x | 0.70 | meets |
| matmul_fiber | forms | 0.1995 | 0.99x | 0.1784 | 0.88x | 0.89 | meets |

| suite | target | dovy | dovyc |
|---|---:|---:|---:|
| apps | 1.10x | 2.06x | 2.08x |
| autovec | 1.05x | 1.01x | 1.03x |
| forms | 1.10x | 0.87x | 0.92x |
| general | 1.10x | 0.86x | 0.84x |
| numeric | 1.05x | 0.95x | 1.02x |
| simd | 1.05x | 0.93x | 0.96x |
