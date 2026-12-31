# `speed-joined` against Dovy 0.5.7 and C, Linux x86-64

Measured on 2026-12-31 (UTC), between 16:58 and 17:10.

- Now: `speed-joined` at `b2f15321f`. Before: 0.5.7 at `c1ca1edb8`. Both compilers built on this machine with `bench-env.sh` loaded (clang 23.1.7), rustc 1.101.0.
- Machine: Intel Xeon Processor @ 2.10GHz, 4 cores, 15 GB, a shared cloud machine. It did not restart during the run (`uptime -s` 16:43:48 before and after).
- `bench/compare.py --runs 9 --no-builds --languages Dovy,C`, with 0.5.7 as `--dovy-before`, so the three run in the same rounds. `mapreduce`: 31 rounds. Median, wall time with start-up. Builds are `dovy build --release --cpu x86-64-v3` and `clang -O3 -march=x86-64-v3`.
- All outputs agree (`--quick` first, then the warm-up run of every program at full size).
- **The machine is noisy.** The middle half of the nine runs lies 10 to 40% apart for many programs (table at the end). A ratio from nine rounds within that spread says little. The instruction counts and the runs of 41 rounds are being added; until then read the single rows with care and the means as a first figure.

## Times

| Program | Rounds | Dovy 0.5.7, ms | Dovy now, ms | C, ms | now / 0.5.7 | now / C | Instructions 0.5.7, M | now, M | C, M | Instr. now / 0.5.7 | Code changed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| nbody | 9 | 151 | 154 | 159 | 1.023 | 0.971 |  |  |  |  |  |
| spectral-norm | 9 | 227 | 228 | 246 | 1.005 | 0.929 |  |  |  |  |  |
| binary-trees | 9 | 405 | 471 | 326 | 1.161 | 1.445 |  |  |  |  |  |
| dot | 9 | 267 | 267 | 277 | 0.999 | 0.962 |  |  |  |  |  |
| fft | 9 | 93.5 | 83.7 | 76.7 | 0.896 | 1.091 |  |  |  |  |  |
| montecarlo | 9 | 121 | 128 | 122 | 1.061 | 1.049 |  |  |  |  |  |
| simd-dot | 9 | 139 | 141 | 139 | 1.013 | 1.013 |  |  |  |  |  |
| quantized-dot | 9 | 13.6 | 13.3 | 13.3 | 0.977 | 1.000 |  |  |  |  |  |
| simd-clamp | 9 | 104 | 95.5 | 122 | 0.918 | 0.782 |  |  |  |  |  |
| hashmap | 9 | 99.9 | 97.3 | 78.3 | 0.974 | 1.243 |  |  |  |  |  |
| words | 9 | 30.4 | 28.2 | 28.1 | 0.928 | 1.005 |  |  |  |  |  |
| regex | 9 | 85.6 | 66.7 | 240 | 0.779 | 0.277 |  |  |  |  |  |
| fannkuch | 9 | 192 | 199 | 214 | 1.037 | 0.933 |  |  |  |  |  |
| levenshtein | 9 | 160 | 143 | 145 | 0.897 | 0.987 |  |  |  |  |  |
| matmul | 9 | 29.1 | 28.4 | 32.9 | 0.977 | 0.864 |  |  |  |  |  |
| stencil | 9 | 64.2 | 53.2 | 63.0 | 0.828 | 0.845 |  |  |  |  |  |
| format | 9 | 37.1 | 25.9 | 27.5 | 0.698 | 0.941 |  |  |  |  |  |
| append | 9 | 60.2 | 33.6 | 32.7 | 0.558 | 1.026 |  |  |  |  |  |
| sort | 9 | 64.0 | 60.5 | 57.7 | 0.947 | 1.049 |  |  |  |  |  |
| dispatch | 9 | 80.4 | 81.3 | 76.1 | 1.011 | 1.069 |  |  |  |  |  |
| pipeline | 9 | 39.5 | 39.3 | 32.7 | 0.996 | 1.203 |  |  |  |  |  |
| channels | 9 | 48.5 | 48.0 | 224 | 0.989 | 0.215 |  |  |  |  |  |
| knucleotide | 9 | 125 | 115 | 109 | 0.920 | 1.053 |  |  |  |  |  |
| saxpy | 9 | 144 | 136 | 153 | 0.941 | 0.888 |  |  |  |  |  |
| int-sum | 9 | 428 | 391 | 358 | 0.916 | 1.094 |  |  |  |  |  |
| interpreter | 9 | 286 | 209 | 232 | 0.730 | 0.899 |  |  |  |  |  |
| raytracer | 9 | 69.9 | 101 | 81.6 | 1.440 | 1.233 |  |  |  |  |  |
| logs | 9 | 138 | 112 | 108 | 0.808 | 1.039 |  |  |  |  |  |
| json | 9 | 192 | 170 | 145 | 0.886 | 1.173 |  |  |  |  |  |
| graph | 9 | 791 | 626 | 629 | 0.791 | 0.996 |  |  |  |  |  |
| tasks | 9 | 1,129 | 772 | 309 | 0.684 | 2.496 |  |  |  |  |  |
| mapreduce | 31 | 263 | 268 | 269 | 1.022 | 0.996 |  |  |  |  |  |
| inventory | 9 | 1,448 | 1,267 | 1,066 | 0.875 | 1.188 |  |  |  |  |  |
| parcels | 9 | 988 | 948 | 487 | 0.960 | 1.946 |  |  |  |  |  |
| richards | 9 | 1,621 | 1,766 | 903 | 1.089 | 1.956 |  |  |  |  |  |
| deltablue | 9 | 797 | 635 | 564 | 0.796 | 1.126 |  |  |  |  |  |
| havlak | 9 | 726 | 602 | 468 | 0.829 | 1.287 |  |  |  |  |  |
| cd | 9 | 784 | 609 | 614 | 0.777 | 0.992 |  |  |  |  |  |

Geometric means (below 1 in the first column: faster than 0.5.7; above 1 in the second: slower than C):

| | now / 0.5.7 | now / C | 0.5.7 / C | Instructions, now / 0.5.7 |
|---|---|---|---|---|
| All 38 (38) | 0.913 | 1.013 | 1.110 | |
| 25 kernels (25) | 0.929 | 0.902 | 0.971 | |
| 13 whole programs (13) | 0.882 | 1.267 | 1.437 | |

The four forms of `matmul` are in Dovy and C only and are not in the means:

| Program | Rounds | Dovy 0.5.7, ms | Dovy now, ms | C, ms | now / 0.5.7 | now / C | Instructions 0.5.7, M | now, M | C, M | Instr. now / 0.5.7 | Code changed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| matmul_while | 9 | 41.9 | 45.9 | 54.3 | 1.096 | 0.845 |  |  |  |  |  |
| matmul_helper | 9 | 49.4 | 48.6 | 51.1 | 0.983 | 0.951 |  |  |  |  |  |
| matmul_value | 9 | 35.0 | 36.7 | 42.2 | 1.049 | 0.869 |  |  |  |  |  |
| matmul_fiber | 9 | 41.1 | 47.4 | 40.4 | 1.153 | 1.175 |  |  |  |  |  |

## Spread

How far apart the middle half of the runs lie, in percent of the median.

| Program | Dovy 0.5.7 | Dovy now | C |
|---|---|---|---|
| nbody | 9.1 | 15.5 | 18.5 |
| spectral-norm | 13.8 | 15.0 | 9.0 |
| binary-trees | 11.5 | 15.9 | 14.5 |
| dot | 2.2 | 9.1 | 7.2 |
| fft | 6.0 | 3.5 | 4.0 |
| montecarlo | 4.4 | 12.9 | 6.0 |
| simd-dot | 8.5 | 15.3 | 4.9 |
| quantized-dot | 5.8 | 7.9 | 7.1 |
| simd-clamp | 6.6 | 7.8 | 4.0 |
| hashmap | 7.8 | 17.9 | 9.4 |
| words | 3.2 | 10.3 | 0.3 |
| regex | 24.8 | 28.3 | 25.6 |
| fannkuch | 7.0 | 4.5 | 7.1 |
| levenshtein | 23.4 | 35.9 | 20.5 |
| matmul | 24.0 | 16.2 | 11.1 |
| stencil | 40.9 | 17.9 | 2.5 |
| format | 41.2 | 17.4 | 11.0 |
| append | 18.8 | 10.8 | 19.1 |
| sort | 22.4 | 35.4 | 22.5 |
| dispatch | 3.3 | 16.3 | 2.4 |
| pipeline | 7.0 | 5.1 | 4.5 |
| channels | 3.3 | 2.7 | 6.8 |
| knucleotide | 33.8 | 15.3 | 25.2 |
| saxpy | 10.3 | 10.2 | 13.4 |
| int-sum | 10.0 | 16.0 | 10.7 |
| interpreter | 21.0 | 39.1 | 8.7 |
| raytracer | 3.9 | 18.4 | 4.4 |
| logs | 16.3 | 11.3 | 6.5 |
| json | 15.8 | 26.6 | 5.2 |
| graph | 29.3 | 10.3 | 19.9 |
| tasks | 17.9 | 31.8 | 23.5 |
| mapreduce | 72.8 | 17.6 | 69.9 |
| inventory | 10.1 | 9.2 | 13.2 |
| parcels | 9.2 | 9.4 | 14.7 |
| richards | 20.9 | 12.8 | 11.0 |
| deltablue | 39.0 | 63.2 | 4.5 |
| havlak | 52.6 | 33.2 | 35.2 |
| cd | 44.1 | 7.9 | 11.9 |
| matmul_while | 28.4 | 5.6 | 23.8 |
| matmul_helper | 25.0 | 17.9 | 8.0 |
| matmul_value | 38.3 | 17.6 | 15.3 |
| matmul_fiber | 21.9 | 23.2 | 24.2 |
