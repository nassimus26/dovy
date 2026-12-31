# Speed of `speed-joined` against 0.5.7 and C

Measured on 2026-12-31 (UTC) by the measuring session of lane 13. Result files: [the page](bench/results/2026-12-31-speed-joined-linux-x64.md) and [its JSON](bench/results/2026-12-31-speed-joined-linux-x64.json).

- **Now:** `speed-joined` at `b2f15321f` (the tip of `origin/speed-joined` at 16:44 UTC). **Before:** 0.5.7 at `c1ca1edb8`.
- **Joins on the first-parent line, in this order:** lane8-shared-tasks (`1e8e2c2`), lane9-ui-finish (`5a98684`), lane4-library (`0573f83`), lane3-list-values (`9247c38`), lane2-text (`566ec6d`), lane5-modern-db-cache (`f6f866e`), lane6-modern-stream-ui (`7604215`), lane1-numbers (`b2f1532`). They stand on `main` at `9c25cef`, which is 0.5.7 plus 13 later commits.
- **Machine:** Linux x86-64, Intel Xeon Processor @ 2.10GHz, 4 cores, 15 GB, a shared cloud machine. Up since 16:43:48 UTC and not restarted during any run. Nothing else ran beside a timed run.
- **Toolchains:** clang 23.1.7 through `bench-env.sh` (loaded before every Dovy build), rustc 1.101.0. Dovy: `dovy build --release --cpu x86-64-v3`. C: `clang -O3 -march=x86-64-v3`.
- **Outputs:** all 42 programs print the same results with 0.5.7, with `speed-joined`, in the plain form and in C (`--quick`, then the warm-up run at full size).

## Times and instructions

- Times: `bench/compare.py --no-builds --languages Dovy,C` with 0.5.7 as `--dovy-before`, so the three run in the same rounds. Median, wall time with start-up. Nine rounds; 31 for `mapreduce`; 41 for the fifteen programs that were repeated, and their figures replace those of nine rounds.
- Instructions: `valgrind --tool=callgrind` (Ir), the same binaries, the same sizes, in millions. `tasks` and `parcels` have no count: valgrind stops with "VG_N_SEGMENTS is too low" on their fiber stacks.
- Functions changed: how many functions of the program differ between the two compilers, with addresses taken out (`objdump -d`, jump targets and data addresses removed, padding ignored). The whole `.text` differs for all 42 programs, because 16 to 56 functions of the runtime changed. So the column counts the program's own functions; "no" means the program's own code is the same.
- **This machine is noisy.** A program runs at one of two speeds, about 25% apart, and changes between them from run to run (C's `fannkuch` alone: best 0.169 s, median 0.211 s over 25 runs). The middle half of the runs lies 10 to 30% apart for most programs. With 41 rounds a ratio is still uncertain by about 5%. Read a time ratio between 0.95 and 1.05 as "level". The instruction counts do not move.

| Program | Rounds | Dovy 0.5.7, ms | Dovy now, ms | C, ms | now / 0.5.7 | now / C | Instructions 0.5.7, M | now, M | C, M | Instr. now / 0.5.7 | Functions changed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| nbody | 9 | 151 | 154 | 159 | 1.023 | 0.971 | 655 | 655 | 535 | 1.000 | 1 of 2 |
| spectral-norm | 9 | 227 | 228 | 246 | 1.005 | 0.929 | 1,715 | 1,714 | 1,173 | 1.000 | 1 of 3 |
| binary-trees | 41 | 464 | 447 | 344 | 0.964 | 1.300 | 5,915 | 5,916 | 2,806 | 1.000 | 1 of 4 |
| dot | 9 | 267 | 267 | 277 | 0.999 | 0.962 | 370 | 370 | 299 | 1.000 | 1 of 1 |
| fft | 9 | 93.5 | 83.7 | 76.7 | 0.896 | 1.091 | 787 | 417 | 291 | 0.530 | 4 of 5 |
| montecarlo | 41 | 124 | 123 | 122 | 0.992 | 1.013 | 404 | 404 | 414 | 1.000 | 1 of 1 |
| simd-dot | 9 | 139 | 141 | 139 | 1.013 | 1.013 | 226 | 226 | 160 | 1.000 | 1 of 1 |
| quantized-dot | 9 | 13.6 | 13.3 | 13.3 | 0.977 | 1.000 | 127 | 127 | 122 | 1.000 | no |
| simd-clamp | 9 | 104 | 95.5 | 122 | 0.918 | 0.782 | 1,010 | 969 | 457 | 0.959 | 1 of 1 |
| hashmap | 9 | 99.9 | 97.3 | 78.3 | 0.974 | 1.243 | 278 | 278 | 97 | 0.999 | 16 of 60 |
| words | 9 | 30.4 | 28.2 | 28.1 | 0.928 | 1.005 | 258 | 250 | 146 | 0.968 | 71 of 117 |
| regex | 9 | 85.6 | 66.7 | 240 | 0.779 | 0.277 | 780 | 771 | 3,813 | 0.988 | 187 of 250 |
| fannkuch | 41 | 210 | 206 | 217 | 0.980 | 0.951 | 1,360 | 1,360 | 1,079 | 1.000 | 1 of 1 |
| levenshtein | 9 | 160 | 143 | 145 | 0.897 | 0.987 | 1,700 | 1,190 | 1,043 | 0.700 | 7 of 7 |
| matmul | 9 | 29.1 | 28.4 | 32.9 | 0.977 | 0.864 | 118 | 101 | 78 | 0.860 | 1 of 1 |
| stencil | 9 | 64.2 | 53.2 | 63.0 | 0.828 | 0.845 | 178 | 117 | 134 | 0.660 | 7 of 7 |
| format | 9 | 37.1 | 25.9 | 27.5 | 0.698 | 0.941 | 521 | 336 | 182 | 0.645 | 6 of 6 |
| append | 9 | 60.2 | 33.6 | 32.7 | 0.558 | 1.026 | 561 | 253 | 204 | 0.451 | 6 of 6 |
| sort | 41 | 64.9 | 67.4 | 56.2 | 1.039 | 1.198 | 288 | 287 | 140 | 0.996 | 10 of 41 |
| dispatch | 41 | 90.6 | 87.7 | 80.0 | 0.967 | 1.096 | 148 | 148 | 132 | 1.000 | no |
| pipeline | 41 | 41.9 | 39.8 | 35.0 | 0.948 | 1.135 | 129 | 129 | 76 | 1.000 | no |
| channels | 9 | 48.5 | 48.0 | 224 | 0.989 | 0.215 | 328 | 327 | 79 | 0.997 | 2 of 20 |
| knucleotide | 9 | 125 | 115 | 109 | 0.920 | 1.053 | 791 | 780 | 232 | 0.985 | 22 of 72 |
| saxpy | 9 | 144 | 136 | 153 | 0.941 | 0.888 | 276 | 216 | 216 | 0.781 | 1 of 1 |
| int-sum | 41 | 417 | 394 | 368 | 0.946 | 1.072 | 1,245 | 1,277 | 451 | 1.026 | 1 of 1 |
| interpreter | 41 | 233 | 240 | 254 | 1.031 | 0.945 | 2,361 | 2,428 | 2,203 | 1.029 | 129 of 181 |
| raytracer | 41 | 75.1 | 80.3 | 85.2 | 1.069 | 0.943 | 820 | 820 | 656 | 1.000 | 1 of 7 |
| logs | 41 | 161 | 139 | 115 | 0.863 | 1.213 | 1,420 | 1,322 | 802 | 0.931 | 122 of 175 |
| json | 41 | 224 | 199 | 174 | 0.888 | 1.140 | 1,970 | 1,833 | 981 | 0.931 | 38 of 58 |
| graph | 9 | 791 | 626 | 629 | 0.791 | 0.996 | 1,453 | 1,453 | 888 | 1.000 | 2 of 8 |
| tasks | 9 | 1,129 | 772 | 309 | 0.684 | 2.496 |  |  | 726 |  | 2 of 14 |
| mapreduce | 31 | 263 | 268 | 269 | 1.022 | 0.996 | 10,320 | 10,322 | 7,034 | 1.000 | 14 of 89 |
| inventory | 9 | 1,448 | 1,267 | 1,066 | 0.875 | 1.188 | 3,141 | 3,030 | 1,835 | 0.965 | 84 of 221 |
| parcels | 9 | 988 | 948 | 487 | 0.960 | 1.946 |  |  | 3,202 |  | 621 of 1172 |
| richards | 41 | 1,605 | 1,586 | 761 | 0.988 | 2.084 | 23,046 | 23,046 | 5,890 | 1.000 | 1 of 18 |
| deltablue | 9 | 797 | 635 | 564 | 0.796 | 1.126 | 8,992 | 8,900 | 3,166 | 0.990 | 25 of 129 |
| havlak | 9 | 726 | 602 | 468 | 0.829 | 1.287 | 7,111 | 7,111 | 3,751 | 1.000 | 10 of 68 |
| cd | 9 | 784 | 609 | 614 | 0.777 | 0.992 | 9,818 | 8,223 | 4,887 | 0.838 | 28 of 121 |

Geometric means. First column below 1: faster than 0.5.7. Second column above 1: slower than C.

| | now / 0.5.7 | now / C | 0.5.7 / C | Instructions, now / 0.5.7 |
|---|---|---|---|---|
| All 38 (38) | 0.906 | 1.011 | 1.116 | 0.908 |
| 25 kernels (25) | 0.919 | 0.900 | 0.980 | 0.883 |
| 13 whole programs (13) | 0.883 | 1.264 | 1.432 | 0.970 |

The four forms of `matmul` exist in Dovy and C only. They are not in the means:

| Program | Rounds | Dovy 0.5.7, ms | Dovy now, ms | C, ms | now / 0.5.7 | now / C | Instructions 0.5.7, M | now, M | C, M | Instr. now / 0.5.7 | Functions changed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| matmul_while | 41 | 44.6 | 45.7 | 49.2 | 1.024 | 0.928 | 146 | 129 | 127 | 0.880 | 1 of 1 |
| matmul_helper | 9 | 49.4 | 48.6 | 51.1 | 0.983 | 0.951 | 146 | 128 | 127 | 0.877 | 1 of 1 |
| matmul_value | 41 | 45.9 | 45.6 | 48.2 | 0.992 | 0.945 | 142 | 131 | 127 | 0.923 | 1 of 1 |
| matmul_fiber | 41 | 48.7 | 46.1 | 51.8 | 0.947 | 0.890 | 153 | 129 | 127 | 0.845 | 5 of 6 |



