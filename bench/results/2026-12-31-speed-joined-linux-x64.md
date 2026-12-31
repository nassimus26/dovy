# `speed-joined` against Dovy 0.5.7 and C, Linux x86-64

Measured on 2026-12-31 (UTC), 16:58 to 19:07. The summary, with the programs still behind C, is in `SPEED-JOINED.md` at the root.

- **Now:** `speed-joined` at `d7e9031` (lane 7 joined). The first run was on `b2f15321f`. The join of lane 7 changes the code of 11 programs (cd, deltablue, inventory, json, logs, mapreduce, matmul_fiber, nbody, parcels, regex, sort); those were measured again on `d7e9031`, all three columns. The other 31 have the same machine code at both tips, so their figures stand.
- **Before:** 0.5.7 at `c1ca1edb8`.
- **Joins on the first-parent line, in this order:** lane8-shared-tasks (`1e8e2c2`), lane9-ui-finish (`5a98684`), lane4-library (`0573f83`), lane3-list-values (`9247c38`), lane2-text (`566ec6d`), lane5-modern-db-cache (`f6f866e`), lane6-modern-stream-ui (`7604215`), lane1-numbers (`b2f1532`), lane7-ui (`6efcd98`, then `d7e9031`). They stand on `main` at `9c25cef`, which is 0.5.7 plus 13 later commits.
- **Machine:** Linux x86-64, Intel Xeon Processor @ 2.10GHz, 4 cores, 15 GB, a shared cloud machine. Up since 16:43:48 UTC and not restarted during any run. Nothing else ran beside a timed run.
- **Toolchains:** clang 23.1.7 through `bench-env.sh` (loaded before every Dovy build), rustc 1.101.0. Dovy: `dovy build --release --cpu x86-64-v3`. C: `clang -O3 -march=x86-64-v3`.
- **Outputs:** all 42 programs print the same results with 0.5.7, with `speed-joined`, in the plain form and in C (`--quick`, then the warm-up run at full size).

## Times and instructions

- Times: `bench/compare.py --no-builds --languages Dovy,C` with 0.5.7 as `--dovy-before`, so the three run in the same rounds. Median, wall time with start-up. Nine rounds; 31 for `mapreduce`; 41 for the programs that were repeated and 101 for five of them (nbody, int-sum, interpreter, raytracer, parcels); the longest run of a program is the one in the table. The Rounds column says which.
- Instructions: `valgrind --tool=callgrind` (Ir), the same binaries, the same sizes, in millions. `tasks` and `parcels` have no count: valgrind stops with "VG_N_SEGMENTS is too low" on their fiber stacks.
- Functions changed: how many functions of the program differ between the two compilers, with addresses taken out (`objdump -d`, jump targets and data addresses removed, padding ignored). The whole `.text` differs for all 42 programs, because 16 to 56 functions of the runtime changed. So the column counts the program's own functions; "no" means the program's own code is the same.
- **This machine is noisy.** A program runs at one of two speeds, about 25% apart, and changes between them from run to run (C's `fannkuch` alone: best 0.169 s, median 0.211 s over 25 runs). The middle half of the runs lies 10 to 30% apart for most programs. With 41 rounds a ratio is still uncertain by about 5%. Read a time ratio between 0.95 and 1.05 as "level". The instruction counts do not move.

| Program | Rounds | Dovy 0.5.7, ms | Dovy now, ms | C, ms | now / 0.5.7 | now / C | Instructions 0.5.7, M | now, M | C, M | Instr. now / 0.5.7 | Functions changed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| nbody | 101 | 153 | 171 | 161 | 1.118 | 1.062 | 655 | 640 | 535 | 0.977 | 2 of 2 |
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
| regex | 41 | 78.9 | 77.8 | 276 | 0.986 | 0.281 | 780 | 771 | 3,813 | 0.988 | 187 of 250 |
| fannkuch | 41 | 210 | 206 | 217 | 0.980 | 0.951 | 1,360 | 1,360 | 1,079 | 1.000 | 1 of 1 |
| levenshtein | 9 | 160 | 143 | 145 | 0.897 | 0.987 | 1,700 | 1,190 | 1,043 | 0.700 | 7 of 7 |
| matmul | 9 | 29.1 | 28.4 | 32.9 | 0.977 | 0.864 | 118 | 101 | 78 | 0.860 | 1 of 1 |
| stencil | 9 | 64.2 | 53.2 | 63.0 | 0.828 | 0.845 | 178 | 117 | 134 | 0.660 | 7 of 7 |
| format | 9 | 37.1 | 25.9 | 27.5 | 0.698 | 0.941 | 521 | 336 | 182 | 0.645 | 6 of 6 |
| append | 9 | 60.2 | 33.6 | 32.7 | 0.558 | 1.026 | 561 | 253 | 204 | 0.451 | 6 of 6 |
| sort | 41 | 72.1 | 70.0 | 61.5 | 0.971 | 1.138 | 288 | 287 | 140 | 0.996 | 11 of 41 |
| dispatch | 41 | 90.6 | 87.7 | 80.0 | 0.967 | 1.096 | 148 | 148 | 132 | 1.000 | no |
| pipeline | 41 | 41.9 | 39.8 | 35.0 | 0.948 | 1.135 | 129 | 129 | 76 | 1.000 | no |
| channels | 9 | 48.5 | 48.0 | 224 | 0.989 | 0.215 | 328 | 327 | 79 | 0.997 | 2 of 20 |
| knucleotide | 9 | 125 | 115 | 109 | 0.920 | 1.053 | 791 | 780 | 232 | 0.985 | 22 of 72 |
| saxpy | 9 | 144 | 136 | 153 | 0.941 | 0.888 | 276 | 216 | 216 | 0.781 | 1 of 1 |
| int-sum | 101 | 419 | 395 | 362 | 0.944 | 1.093 | 1,245 | 1,277 | 451 | 1.026 | 1 of 1 |
| interpreter | 101 | 235 | 242 | 248 | 1.030 | 0.978 | 2,361 | 2,428 | 2,203 | 1.029 | 129 of 181 |
| raytracer | 101 | 87.8 | 77.8 | 91.4 | 0.885 | 0.851 | 820 | 820 | 656 | 1.000 | 1 of 7 |
| logs | 41 | 167 | 153 | 131 | 0.917 | 1.169 | 1,420 | 1,321 | 802 | 0.930 | 122 of 175 |
| json | 41 | 232 | 215 | 191 | 0.925 | 1.127 | 1,970 | 1,833 | 981 | 0.931 | 38 of 58 |
| graph | 9 | 791 | 626 | 629 | 0.791 | 0.996 | 1,453 | 1,453 | 888 | 1.000 | 2 of 8 |
| tasks | 9 | 1,129 | 772 | 309 | 0.684 | 2.496 |  |  | 726 |  | 2 of 14 |
| mapreduce | 31 | 280 | 280 | 249 | 1.000 | 1.121 | 10,320 | 10,330 | 7,034 | 1.001 | 15 of 89 |
| inventory | 9 | 1,389 | 1,268 | 1,194 | 0.913 | 1.062 | 3,141 | 3,009 | 1,835 | 0.958 | 84 of 221 |
| parcels | 101 | 981 | 988 | 451 | 1.007 | 2.192 |  |  | 3,202 |  | 621 of 1172 |
| richards | 41 | 1,605 | 1,586 | 761 | 0.988 | 2.084 | 23,046 | 23,046 | 5,890 | 1.000 | 1 of 18 |
| deltablue | 41 | 620 | 606 | 552 | 0.978 | 1.099 | 8,992 | 8,900 | 3,166 | 0.990 | 25 of 129 |
| havlak | 9 | 726 | 602 | 468 | 0.829 | 1.287 | 7,111 | 7,111 | 3,751 | 1.000 | 10 of 68 |
| cd | 9 | 784 | 568 | 677 | 0.724 | 0.838 | 9,818 | 8,223 | 4,887 | 0.838 | 28 of 121 |

Geometric means. First column below 1: faster than 0.5.7. Second column above 1: slower than C.

| | now / 0.5.7 | now / C | 0.5.7 / C | Instructions, now / 0.5.7 |
|---|---|---|---|---|
| All 38 (38) | 0.915 | 1.008 | 1.102 | 0.908 |
| 25 kernels (25) | 0.928 | 0.903 | 0.973 | 0.882 |
| 13 whole programs (13) | 0.891 | 1.247 | 1.399 | 0.969 |

The four forms of `matmul` exist in Dovy and C only. They are not in the means:

| Program | Rounds | Dovy 0.5.7, ms | Dovy now, ms | C, ms | now / 0.5.7 | now / C | Instructions 0.5.7, M | now, M | C, M | Instr. now / 0.5.7 | Functions changed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| matmul_while | 41 | 44.6 | 45.7 | 49.2 | 1.024 | 0.928 | 146 | 129 | 127 | 0.880 | 1 of 1 |
| matmul_helper | 9 | 49.4 | 48.6 | 51.1 | 0.983 | 0.951 | 146 | 128 | 127 | 0.877 | 1 of 1 |
| matmul_value | 41 | 45.9 | 45.6 | 48.2 | 0.992 | 0.945 | 142 | 131 | 127 | 0.923 | 1 of 1 |
| matmul_fiber | 41 | 48.6 | 46.3 | 49.7 | 0.953 | 0.930 | 153 | 128 | 127 | 0.840 | 5 of 6 |

## Regressions against 0.5.7

Found by instruction count, which does not move, then by time. Each cause was found by building the compiler at every join of the first-parent line, then at the commits inside the lane. The count after each join, for every program, is in [the results page](2026-12-31-speed-joined-linux-x64.md#instructions-after-each-join) and in `bench/results/2026-12-31-speed-joined-steps-linux-x64.json`.

| Program | What | Join | Commit inside the lane |
|---|---|---|---|
| nbody | **12 to 14% slower** (101 rounds: median 1.118, in pairs 1.122, best runs 1.121; 41 rounds before: 1.140), with 2.3% fewer instructions (655.4 M to 640.4 M) | lane7-ui (`6efcd98`) | `1851740` "The value of a const, a count that is no variable's, and a function of some builds are known to the proofs" |
| interpreter | 2.85% more instructions (2,361 M to 2,428 M); time 1.03 at 41 rounds and 1.03 at 101 | lane9-ui-finish (`5a98684`) | `ffb8b31` "A release build lays its code out as the program reaches it" |
| int-sum | 2.58% more instructions (1,245 M to 1,277 M); not slower in time (0.94 at 101 rounds) | lane1-numbers (`b2f1532`) | `e947288` "Loops on lists: fewer checks left in `while` loops" |

- **nbody.** On `b2f15321f` it was level (1.02 at nine rounds, same instructions as 0.5.7). On `d7e9031` it is 14% slower. Lane 7's commits up to `22aefaa` leave it at 655.4 M instructions; `1851740` brings 640.4 M. In the new code the hot loop of `main` keeps a vector on the stack: each turn loads it and stores it again in the same slot (`vmovapd 0x20(%rsp),%ymm0` then `vmovapd %ymm0,0x20(%rsp)`), so one turn waits for the store of the one before. That is the likely reason for more time with fewer instructions; it was read in the code, not proved by a trial.
- **interpreter.** 2,361.1 M at `3c598eb`, the commit before, and 2,428.6 M at `ffb8b31`. Lane 1's branch, which does not hold that commit, runs 2,350.6 M. The same commit adds 0.7% to `logs` (1,426.9 M to 1,436.7 M), which lane 2 then lowers by 7.7%.
- **int-sum.** 1,245.3 M before lane 1, 1,277.4 M at its first commit `e947288` and at every later one. Still 2.8 times C's instructions; C does not check the additions.
- **Looked slower, are not.** `raytracer` was 1.44 at nine rounds and 1.07 at 41; at 101 rounds it is 0.89 at the median, 0.97 in pairs and 1.00 at the best run, with the same instructions (820.3 M). `parcels` was 1.10 at 41 rounds on `d7e9031`; at 101 rounds it is 1.01. `sort` was 1.04 on `b2f15321f` and is 0.97 on `d7e9031`, with 0.35% fewer instructions. `binary-trees`, `richards`, `montecarlo` and `fannkuch` were 1.04 to 1.16 at nine rounds and are 0.96 to 0.99 at 41, with the same instructions.
- **`hashmap`, `knucleotide` and `channels`** change their instruction count by 1 to 3% from one build to the next, up and down, with no pattern. Their small steps are not findings.

### The known suspects

- **Stream, LZ4 block (lane 6).** Lane 6's benchmark is not in the repository, so the two LZ4 functions of `stream/broker/src/codecs.dovy` were taken out of each tree into one program that decodes a frame of 1 MB 60 times (source kept outside the repository). Instructions: 0.5.7 with its source 1,342.6 M; now with lane 6's source 1,300.4 M, **3.1% fewer**. Time over 41 rounds in turn: median 159.1 ms and 163.6 ms (+2.8%), best 125.0 and 124.9, first quarter 151.6 and 151.4. So no slowdown is seen; lane 6's 9.5% was where the code landed, or noise. One thing was found: the **old source** takes 1,388.0 M with the compiler of now, 3.4% more than with 0.5.7. Of that, 0.5% comes with lane 3's join (`9247c38`) and 2.9% with lane 2's (`566ec6d`). Lane 6's rewrite of the match loop hides it (its source: 1,287.4 M with 0.5.7, 1,300.4 M now, +1.0%, all at lane 2's join).
- **`logs` and `json` after lane 2.** Lane 2's join lowers both: `logs` by 7.70% and `json` by 6.91% in instructions. Against 0.5.7 they now run 7.0% and 6.9% fewer, and take 0.92 and 0.93 of the time (41 rounds). Whether the join gives more instructions than lane 2's branch alone was not measured here.
- **`dispatch`, `sort`, `pipeline`.** No 0.5.6 compiler was built here. Against 0.5.7: `dispatch` and `pipeline` have the same code in the program and the same instructions (41 rounds: 0.97 and 0.95); `sort` is above.

## Instructions after each join

Change of the instruction count at each step of the first-parent line, in percent, on `b2f15321f` and the joins before it. The first column is 0.5.7 in millions; `main` is `9c25cef`. `tasks` and `parcels` cannot be counted.

| Program | 0.5.7, M | main | lane8 | lane9 | lane4 | lane3 | lane2 | lane5 | lane6 | lane1 | all |
|---|---|---|---|---|---|---|---|---|---|---|---|
| append | 561 |  |  |  |  |  | **-54.87** |  |  |  | -54.87 |
| binary-trees | 5,915 |  |  |  |  |  |  |  |  |  | +0.01 |
| cd | 9,818 |  |  | -0.13 |  | **-16.11** |  |  |  |  | -16.25 |
| channels | 328 | **+1.69** | **-0.58** | -0.37 | **+1.98** | **-1.02** | +0.41 | -0.47 |  | **-1.95** | -0.32 |
| deltablue | 8,992 |  |  |  |  | **-1.07** |  |  |  | +0.08 | -1.02 |
| dispatch | 148 |  |  |  |  |  |  |  |  |  | -0.01 |
| dot | 370 |  |  |  |  |  |  |  |  |  | +0.00 |
| fannkuch | 1,360 |  |  |  |  |  |  |  |  |  | +0.00 |
| fft | 787 |  |  |  |  |  |  |  |  | **-46.99** | -46.99 |
| format | 521 |  |  |  |  |  | **-35.51** |  |  |  | -35.51 |
| graph | 1,453 |  |  |  |  |  |  |  |  |  | -0.00 |
| hashmap | 278 | **-1.09** | +0.48 | **-2.02** |  |  |  |  |  | **+2.58** | -0.11 |
| havlak | 7,111 |  |  |  |  |  |  |  |  |  | +0.01 |
| int-sum | 1,245 |  |  |  |  |  |  |  |  | **+2.58** | +2.58 |
| interpreter | 2,361 |  |  | **+2.85** |  |  |  |  |  |  | +2.85 |
| inventory | 3,141 | -0.13 | +0.17 | -0.32 | +0.18 | +0.16 | **-3.73** | -0.23 | +0.13 | +0.27 | -3.53 |
| json | 1,970 |  |  |  |  |  | **-6.91** |  |  |  | -6.95 |
| knucleotide | 791 | +0.47 | -0.31 | **-1.63** | **+0.61** | **-1.33** | +0.13 | -0.23 | -0.18 | **+1.03** | -1.48 |
| levenshtein | 1,700 |  |  |  |  |  |  |  |  | **-30.01** | -30.01 |
| logs | 1,420 | +0.22 | -0.17 | **+1.04** | +0.06 |  | **-7.70** | -0.17 | -0.24 | +0.14 | -6.93 |
| mapreduce | 10,320 |  | -0.09 | +0.24 | -0.24 |  | +0.30 | -0.24 | +0.29 | -0.27 | +0.02 |
| matmul | 118 |  |  |  |  |  |  |  |  | **-14.04** | -14.03 |
| matmul_fiber | 153 |  |  |  |  |  |  |  |  | **-15.56** | -15.54 |
| matmul_helper | 146 |  |  |  |  |  |  |  |  | **-12.32** | -12.31 |
| matmul_value | 142 |  |  |  |  |  |  |  |  | **-7.74** | -7.74 |
| matmul_while | 146 |  |  |  |  |  |  |  |  | **-11.97** | -11.98 |
| montecarlo | 404 |  |  |  |  |  |  |  |  |  | +0.00 |
| nbody | 655 |  |  |  |  |  |  |  |  |  | +0.00 |
| pipeline | 129 |  |  |  |  |  |  |  |  |  | -0.00 |
| quantized-dot | 127 |  |  |  |  |  |  |  |  |  | +0.00 |
| raytracer | 820 |  |  |  |  |  |  |  |  |  | +0.00 |
| regex | 780 |  |  |  |  |  | **-1.09** |  |  | -0.07 | -1.20 |
| richards | 23,046 |  |  |  |  |  |  |  |  |  | -0.00 |
| saxpy | 276 |  |  |  |  |  |  |  |  | **-21.94** | -21.94 |
| simd-clamp | 1,010 |  |  |  |  |  |  |  |  | **-4.08** | -4.08 |
| simd-dot | 226 |  |  |  |  |  |  |  |  |  | +0.00 |
| sort | 288 |  |  | **-0.69** |  |  |  |  |  | +0.34 | -0.35 |
| spectral-norm | 1,715 |  |  |  |  |  |  |  |  |  | -0.04 |
| stencil | 178 |  |  |  |  |  |  |  |  | **-34.03** | -34.02 |
| words | 258 |  |  | -0.22 | +0.22 | -0.48 | **-2.50** | +0.05 | -0.10 | -0.12 | -3.16 |

Empty: less than 0.05%. Bold: 0.5% or more. Lane 7's join, on top of these: nbody -2.29%, inventory -0.68%, matmul_fiber -0.57%, the other eight changed programs within 0.1%.

## Spread

How far apart the middle half of the runs lie, in percent of the median.

| Program | Dovy 0.5.7 | Dovy now | C |
|---|---|---|---|
| nbody | 18.3 | 8.2 | 11.5 |
| spectral-norm | 13.8 | 15.0 | 9.0 |
| binary-trees | 32.9 | 30.5 | 15.8 |
| dot | 2.2 | 9.1 | 7.2 |
| fft | 6.0 | 3.5 | 4.0 |
| montecarlo | 8.3 | 16.4 | 10.0 |
| simd-dot | 8.5 | 15.3 | 4.9 |
| quantized-dot | 5.8 | 7.9 | 7.1 |
| simd-clamp | 6.6 | 7.8 | 4.0 |
| hashmap | 7.8 | 17.9 | 9.4 |
| words | 3.2 | 10.3 | 0.3 |
| regex | 29.0 | 30.6 | 23.9 |
| fannkuch | 18.3 | 21.0 | 18.1 |
| levenshtein | 23.4 | 35.9 | 20.5 |
| matmul | 24.0 | 16.2 | 11.1 |
| stencil | 40.9 | 17.9 | 2.5 |
| format | 41.2 | 17.4 | 11.0 |
| append | 18.8 | 10.8 | 19.1 |
| sort | 20.7 | 10.5 | 24.5 |
| dispatch | 17.1 | 12.9 | 10.3 |
| pipeline | 25.2 | 13.7 | 18.7 |
| channels | 3.3 | 2.7 | 6.8 |
| knucleotide | 33.8 | 15.3 | 25.2 |
| saxpy | 10.3 | 10.2 | 13.4 |
| int-sum | 12.4 | 13.7 | 7.4 |
| interpreter | 34.4 | 31.4 | 23.1 |
| raytracer | 36.7 | 35.6 | 22.0 |
| logs | 25.9 | 25.1 | 19.7 |
| json | 24.2 | 22.2 | 18.7 |
| graph | 29.3 | 10.3 | 19.9 |
| tasks | 17.9 | 31.8 | 23.5 |
| mapreduce | 6.9 | 10.1 | 14.1 |
| inventory | 10.3 | 12.9 | 8.7 |
| parcels | 21.0 | 23.2 | 15.4 |
| richards | 18.4 | 13.6 | 13.4 |
| deltablue | 42.1 | 17.1 | 13.9 |
| havlak | 52.6 | 33.2 | 35.2 |
| cd | 49.7 | 24.2 | 12.6 |
| matmul_while | 26.4 | 24.1 | 22.5 |
| matmul_helper | 25.0 | 17.9 | 8.0 |
| matmul_value | 26.7 | 28.9 | 25.2 |
| matmul_fiber | 22.2 | 19.9 | 21.4 |
