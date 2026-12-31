# `speed-joined` against Dovy 0.5.7 and C, Linux x86-64

Measured on 2026-12-31 (UTC), 16:58 to 19:35. The summary, with the programs still behind C, is in `SPEED-JOINED.md` at the root.

- **Now:** `speed-joined` at `d8b3844`: the first joins, then lane 7, the new tips of lanes 1, 2, 3, 4, 7, 8 and 9, and lanes 10, 12 and 11. All 42 programs were measured on it, 19:11 to 19:35 UTC, all three columns, since the runtime changed. Earlier runs were on `b2f15321f` (16:58) and `d7e9031` (18:29); they found the regressions below.
- **Before:** 0.5.7 at `c1ca1edb8`.
- **Joins on the first-parent line, in this order:** lane8-shared-tasks (`1e8e2c2`), lane9-ui-finish (`5a98684`), lane4-library (`0573f83`), lane3-list-values (`9247c38`), lane2-text (`566ec6d`), lane5-modern-db-cache (`f6f866e`), lane6-modern-stream-ui (`7604215`), lane1-numbers (`b2f1532`), lane7-ui (`6efcd98`, then `d7e9031`). Then the second round: lane2-text (`27a28e8`), lane3-list-values (`5dd6c70`), lane4-library (`869e2a2`), lane8-shared-tasks (`3271be1`), lane7-ui (`0821f71`), lane1-numbers (`62f2661`), lane9-ui-finish (`5c1d2a8`), lane10-objects (`fea12f8`), lane12-checks-maps (`c5e960d`), lane11-tasks-web (`2cab067`). They stand on `main` at `9c25cef`, which is 0.5.7 plus 13 later commits.
- **Machine:** Linux x86-64, Intel Xeon Processor @ 2.10GHz, 4 cores, 15 GB, a shared cloud machine. Up since 16:43:48 UTC and not restarted during any run of this page. It restarted at 21:55 UTC, after them; nothing measured after that is mixed in here. Nothing else ran beside a timed run.
- **Toolchains:** clang 23.1.7 through `bench-env.sh` (loaded before every Dovy build), rustc 1.101.0. Dovy: `dovy build --release --cpu x86-64-v3`. C: `clang -O3 -march=x86-64-v3`.
- **Outputs:** all 42 programs print the same results with 0.5.7, with `speed-joined`, in the plain form and in C (`--quick`, then the warm-up run at full size).

## Times and instructions

- Times: `bench/compare.py --no-builds --languages Dovy,C` with 0.5.7 as `--dovy-before`, so the three run in the same rounds. Median, wall time with start-up. Nine rounds; 31 for `mapreduce`; 41 for the programs that had been repeated before or were over 3% slower at nine. The Rounds column says which. On `d7e9031` five programs also ran 101 rounds (nbody 1.118, interpreter 1.030, int-sum 0.944, raytracer 0.885, parcels 1.007). The Rounds column says which.
- Instructions: `valgrind --tool=callgrind` (Ir), the same binaries, the same sizes, in millions. Programs with tasks or threads (`channels`, `mapreduce`, `matmul_fiber`) were counted alone: their count rises when the machine is busy. `tasks` and `parcels` have no count: valgrind stops with "VG_N_SEGMENTS is too low" on their fiber stacks.
- Functions changed: how many functions of the program differ between the two compilers, with addresses taken out (`objdump -d`, jump targets and data addresses removed, padding ignored). The whole `.text` differs for all 42 programs, because 16 to 56 functions of the runtime changed. So the column counts the program's own functions; "no" means the program's own code is the same.
- **This machine is noisy.** A program runs at one of two speeds, about 25% apart, and changes between them from run to run (C's `fannkuch` alone: best 0.169 s, median 0.211 s over 25 runs). The middle half of the runs lies 10 to 30% apart for most programs. With 41 rounds a ratio is still uncertain by about 5%. Read a time ratio between 0.95 and 1.05 as "level". The instruction counts do not move.

| Program | Rounds | Dovy 0.5.7, ms | Dovy now, ms | C, ms | now / 0.5.7 | now / C | Instructions 0.5.7, M | now, M | C, M | Instr. now / 0.5.7 | Functions changed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| nbody | 41 | 152 | 170 | 161 | 1.117 | 1.059 | 655 | 640 | 535 | 0.977 | 2 of 2 |
| spectral-norm | 9 | 224 | 224 | 227 | 1.003 | 0.988 | 1,715 | 1,714 | 1,173 | 1.000 | 1 of 3 |
| binary-trees | 41 | 418 | 403 | 334 | 0.965 | 1.206 | 5,915 | 5,151 | 2,806 | 0.871 | 4 of 4 |
| dot | 9 | 276 | 279 | 297 | 1.011 | 0.938 | 370 | 370 | 299 | 1.000 | 1 of 1 |
| fft | 9 | 119 | 92.0 | 75.7 | 0.773 | 1.216 | 787 | 417 | 291 | 0.530 | 4 of 5 |
| montecarlo | 41 | 122 | 123 | 119 | 1.008 | 1.032 | 404 | 404 | 414 | 1.000 | 1 of 1 |
| simd-dot | 9 | 143 | 137 | 150 | 0.959 | 0.914 | 226 | 226 | 160 | 1.000 | 1 of 1 |
| quantized-dot | 9 | 13.0 | 13.2 | 14.1 | 1.017 | 0.937 | 127 | 127 | 122 | 1.000 | no |
| simd-clamp | 9 | 114 | 94.1 | 121 | 0.825 | 0.777 | 1,010 | 969 | 457 | 0.959 | 1 of 1 |
| hashmap | 41 | 102 | 106 | 78.2 | 1.041 | 1.359 | 278 | 278 | 97 | 0.999 | 16 of 60 |
| words | 9 | 30.7 | 30.5 | 29.0 | 0.995 | 1.054 | 258 | 257 | 146 | 0.998 | 71 of 117 |
| regex | 41 | 75.4 | 79.1 | 315 | 1.049 | 0.251 | 780 | 768 | 3,813 | 0.985 | 194 of 255 |
| fannkuch | 41 | 205 | 199 | 224 | 0.972 | 0.887 | 1,360 | 1,360 | 1,079 | 1.000 | 1 of 1 |
| levenshtein | 9 | 180 | 157 | 140 | 0.873 | 1.128 | 1,700 | 1,190 | 1,043 | 0.700 | 7 of 7 |
| matmul | 9 | 37.3 | 31.7 | 38.3 | 0.850 | 0.829 | 118 | 101 | 78 | 0.860 | 1 of 1 |
| stencil | 9 | 61.5 | 54.3 | 59.6 | 0.883 | 0.911 | 178 | 117 | 134 | 0.660 | 7 of 7 |
| format | 9 | 37.6 | 25.0 | 25.2 | 0.665 | 0.994 | 521 | 332 | 182 | 0.637 | 6 of 6 |
| append | 9 | 48.1 | 27.8 | 28.0 | 0.578 | 0.991 | 561 | 253 | 204 | 0.451 | 6 of 6 |
| sort | 41 | 62.5 | 60.9 | 59.2 | 0.974 | 1.029 | 288 | 287 | 140 | 0.997 | 11 of 41 |
| dispatch | 41 | 82.6 | 82.3 | 78.1 | 0.997 | 1.054 | 148 | 148 | 132 | 1.000 | no |
| pipeline | 41 | 43.2 | 39.7 | 36.1 | 0.920 | 1.098 | 129 | 129 | 76 | 1.000 | 1 of 1 |
| channels | 9 | 52.8 | 40.6 | 237 | 0.769 | 0.171 | 322 | 384 | 79 | 1.192 | 21 of 31 |
| knucleotide | 9 | 118 | 117 | 97.3 | 0.991 | 1.203 | 791 | 779 | 232 | 0.985 | 22 of 72 |
| saxpy | 9 | 150 | 133 | 146 | 0.884 | 0.905 | 276 | 216 | 216 | 0.781 | 1 of 1 |
| int-sum | 41 | 401 | 380 | 364 | 0.948 | 1.044 | 1,245 | 1,277 | 451 | 1.026 | 1 of 1 |
| interpreter | 41 | 200 | 210 | 251 | 1.048 | 0.838 | 2,361 | 2,428 | 2,203 | 1.029 | 133 of 183 |
| raytracer | 41 | 68.8 | 69.8 | 82.1 | 1.014 | 0.850 | 820 | 820 | 656 | 1.000 | 1 of 7 |
| logs | 41 | 130 | 131 | 113 | 1.006 | 1.161 | 1,420 | 1,319 | 802 | 0.929 | 124 of 177 |
| json | 41 | 200 | 186 | 165 | 0.927 | 1.124 | 1,970 | 1,797 | 981 | 0.912 | 38 of 58 |
| graph | 9 | 637 | 551 | 604 | 0.864 | 0.912 | 1,453 | 1,104 | 888 | 0.760 | 4 of 8 |
| tasks | 9 | 1,101 | 403 | 319 | 0.366 | 1.261 |  |  | 726 |  | 14 of 24 |
| mapreduce | 31 | 283 | 275 | 248 | 0.972 | 1.108 | 10,313 | 10,312 | 7,034 | 1.000 | 18 of 90 |
| inventory | 9 | 1,338 | 1,135 | 1,012 | 0.848 | 1.122 | 3,141 | 3,019 | 1,835 | 0.961 | 84 of 221 |
| parcels | 41 | 990 | 755 | 453 | 0.763 | 1.670 |  |  | 3,202 |  | 849 of 1280 |
| richards | 41 | 1,457 | 1,127 | 757 | 0.773 | 1.488 | 23,046 | 14,704 | 5,890 | 0.638 | 9 of 18 |
| deltablue | 41 | 605 | 531 | 543 | 0.877 | 0.978 | 8,992 | 7,280 | 3,166 | 0.810 | 69 of 141 |
| havlak | 9 | 626 | 606 | 396 | 0.968 | 1.530 | 7,111 | 6,504 | 3,751 | 0.915 | 24 of 72 |
| cd | 9 | 772 | 604 | 612 | 0.782 | 0.988 | 9,818 | 8,208 | 4,887 | 0.836 | 39 of 125 |

Geometric means. First column below 1: faster than 0.5.7. Second column above 1: slower than C.

| | now / 0.5.7 | now / C | 0.5.7 / C | Instructions, now / 0.5.7 |
|---|---|---|---|---|
| All 38 (38) | 0.887 | 0.969 | 1.092 | 0.883 |
| 25 kernels (25) | 0.913 | 0.894 | 0.979 | 0.884 |
| 13 whole programs (13) | 0.838 | 1.130 | 1.347 | 0.882 |

The four forms of `matmul` exist in Dovy and C only. They are not in the means:

| Program | Rounds | Dovy 0.5.7, ms | Dovy now, ms | C, ms | now / 0.5.7 | now / C | Instructions 0.5.7, M | now, M | C, M | Instr. now / 0.5.7 | Functions changed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| matmul_while | 41 | 40.7 | 37.8 | 44.4 | 0.929 | 0.852 | 146 | 129 | 127 | 0.880 | 1 of 1 |
| matmul_helper | 9 | 43.3 | 37.7 | 45.6 | 0.872 | 0.828 | 146 | 128 | 127 | 0.877 | 1 of 1 |
| matmul_value | 41 | 35.2 | 36.6 | 41.9 | 1.039 | 0.873 | 142 | 131 | 127 | 0.923 | 1 of 1 |
| matmul_fiber | 41 | 40.9 | 45.1 | 41.4 | 1.102 | 1.089 | 153 | 128 | 127 | 0.840 | 5 of 6 |

## Slower than 0.5.7

Found by instruction count, which does not move, then by time. Each cause was found by building the compiler at every join of the first-parent line, then at the commits inside the lane. The count after each join, for every program, is in [the results page](2026-12-31-speed-joined-linux-x64.md#instructions-after-each-join) and in `bench/results/2026-12-31-speed-joined-steps-linux-x64.json`.

On `d8b3844` every program was measured again, since lane 11's join changes the runtime inside all of them. The three findings below hold there: `nbody` 1.12 (41 rounds, 640.4 M instructions), `interpreter` +2.9% instructions and 1.05 at 41 rounds, `int-sum` +2.6% instructions and 0.95. New at `d8b3844`, in instructions, both from lane11-tasks-web's join (`2cab067`; `c5e960d`, the join before it, does not have them): `channels` +19% (322.2 M to 384.1 M, counted alone; its time is 0.77 of 0.5.7's, so the new channel does more work in less time) and `words` +2.9% against the join before (250.3 M to 257.4 M; level with 0.5.7 in instructions and in time). The commit inside lane 11 was not looked for. `matmul_fiber` showed +8.4% when counted beside three other programs; counted alone it is 128.2 M as before: its count depends on how busy the machine is, and so do `channels` and `mapreduce`, which were counted again alone. Large gains of the same step: `richards` -36%, `graph` -24%, `deltablue` -18%, `binary-trees` -13%, `havlak` -9%; `tasks` takes 0.37 of its time.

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

### Two trials asked by lane 13

Both ran after the machine restarted (up since 21:55:36 UTC), each as its own before and after in the same rounds. The machine was quieter then.

- **Functions at 64 bytes** (`6e04958` of `speed-next`, `-align-all-functions=6`, picked onto `d8b3844`; not pushed). 41 rounds, time with the alignment over time without: nbody 1.00, pipeline 1.00, deltablue 1.00, interpreter 1.01, raytracer 1.01, dispatch **1.04** (in pairs 1.06, best runs 1.06), sort 1.06 (in pairs 1.04, noisy). All 132 functions of `deltablue` begin at a multiple of 64 with it, 30 without. So the alignment brings nothing to these seven, does not repair `nbody`, and costs `dispatch` about 5%.
- **`ui/bench/cpu`, `png`**, lane 7 alone (`f44f6ac9b`, its tree and its compiler) against the join (`d8b3844`), `taskset -c 3`, 41 rounds of `ONLY=png` in turn: the join takes 0.989 of lane 7's time at the median, 0.992 in pairs (middle half 0.975 to 1.001), 0.991 at the best runs, and 0.4% fewer instructions (2,899 M against 2,910 M). The 6% was the loaded machine. The other twelve figures of that benchmark, 21 rounds: none is slower beyond its spread (inspect 1.04 and raster 1.04 at the median, 1.03 and 1.01 at the best runs).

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

Empty: less than 0.05%. Bold: 0.5% or more. This table ends at `b2f15321f`; the later joins are not in it yet. Lane 7's join, on top of these: nbody -2.29%, inventory -0.68%, matmul_fiber -0.57%, the other eight changed programs within 0.1%.

## Spread

How far apart the middle half of the runs lie, in percent of the median.

| Program | Dovy 0.5.7 | Dovy now | C |
|---|---|---|---|
| nbody | 7.5 | 6.3 | 3.8 |
| spectral-norm | 20.1 | 13.9 | 1.7 |
| binary-trees | 32.2 | 22.6 | 21.5 |
| dot | 12.2 | 9.3 | 9.3 |
| fft | 38.4 | 19.0 | 18.5 |
| montecarlo | 10.0 | 8.2 | 9.2 |
| simd-dot | 8.7 | 8.9 | 11.3 |
| quantized-dot | 3.4 | 10.2 | 36.7 |
| simd-clamp | 22.0 | 12.5 | 22.3 |
| hashmap | 13.6 | 13.1 | 7.4 |
| words | 12.0 | 23.0 | 27.8 |
| regex | 32.4 | 30.4 | 43.2 |
| fannkuch | 21.4 | 22.4 | 17.5 |
| levenshtein | 12.1 | 21.6 | 28.8 |
| matmul | 6.1 | 15.8 | 9.7 |
| stencil | 17.8 | 17.4 | 4.2 |
| format | 19.9 | 27.3 | 4.7 |
| append | 37.4 | 30.7 | 7.9 |
| sort | 29.8 | 22.2 | 23.8 |
| dispatch | 13.7 | 14.4 | 12.1 |
| pipeline | 15.1 | 17.6 | 13.9 |
| channels | 14.1 | 3.3 | 11.2 |
| knucleotide | 31.4 | 25.7 | 7.6 |
| saxpy | 8.1 | 11.2 | 8.4 |
| int-sum | 14.4 | 13.1 | 7.2 |
| interpreter | 28.3 | 26.4 | 24.2 |
| raytracer | 22.2 | 15.4 | 15.0 |
| logs | 47.6 | 41.7 | 30.1 |
| json | 35.9 | 35.6 | 26.1 |
| graph | 23.4 | 19.3 | 26.4 |
| tasks | 31.1 | 24.8 | 8.7 |
| mapreduce | 57.9 | 27.6 | 50.6 |
| inventory | 10.8 | 22.1 | 26.9 |
| parcels | 27.1 | 7.6 | 12.3 |
| richards | 22.6 | 25.1 | 11.7 |
| deltablue | 38.0 | 15.8 | 6.0 |
| havlak | 26.4 | 35.5 | 23.5 |
| cd | 19.5 | 12.4 | 16.8 |
| matmul_while | 32.3 | 32.9 | 28.7 |
| matmul_helper | 24.3 | 18.6 | 32.4 |
| matmul_value | 32.3 | 38.3 | 21.6 |
| matmul_fiber | 34.1 | 27.9 | 33.5 |
