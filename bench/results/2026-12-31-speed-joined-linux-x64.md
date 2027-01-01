# `speed-joined` against Dovy 0.5.7 and C, Linux x86-64

Measured on 2026-12-31 (UTC), 16:58 to 04:26 of the next day. The summary, with the programs still behind C, is in `SPEED-JOINED.md` at the root.

- **Now:** `speed-joined` at `72e9c071b`, which holds `release-0.5.7` at `077cd4ecb`. Against `9f8d6a0d9` only the runtime changed (a test clock), in every program. All 42 programs were measured on it, 03:56 to 04:26 UTC on 2027-01-01, all three columns. Earlier runs were on `b2f15321f`, `d7e9031`, `d8b3844`, `80da1cc`, `9f8d6a0d9` and `09ede250f`.
- **Before:** 0.5.7 at `c1ca1edb8`.
- **Joins on the first-parent line, in this order:** lane8-shared-tasks (`1e8e2c2`), lane9-ui-finish (`5a98684`), lane4-library (`0573f83`), lane3-list-values (`9247c38`), lane2-text (`566ec6d`), lane5-modern-db-cache (`f6f866e`), lane6-modern-stream-ui (`7604215`), lane1-numbers (`b2f1532`), lane7-ui (`6efcd98`, then `d7e9031`). Then the second round: lane2-text (`27a28e8`), lane3-list-values (`5dd6c70`), lane4-library (`869e2a2`), lane8-shared-tasks (`3271be1`), lane7-ui (`0821f71`), lane1-numbers (`62f2661`), lane9-ui-finish (`5c1d2a8`), lane10-objects (`fea12f8`), lane12-checks-maps (`c5e960d`), lane11-tasks-web (`2cab067`). Then lane11-tasks-web again (`56dc9f4`), lane10-objects again (`d70ea2d`), `main` at `590ac4243` (`fdd0b9e`) and the zlib work of `speed-next` (`9e47e2f`). They stand on `main` at `9c25cef`, which is 0.5.7 plus 13 later commits.
- **Machine:** Linux x86-64, Intel Xeon Processor @ 2.10GHz, 4 cores, 15 GB, a shared cloud machine. It restarts after each idle hour (21:55, 00:55, 01:55, 02:55, 03:55 UTC). The table below was measured after the last of these, in one piece; the runs on the earlier tips were before it, each in one piece too. Since the restart the machine is quieter (see the spread table). Nothing else ran beside a timed run.
- **Toolchains:** clang 23.1.7 through `bench-env.sh` (loaded before every Dovy build), rustc 1.101.0. Dovy: `dovy build --release --cpu x86-64-v3`. C: `clang -O3 -march=x86-64-v3`.
- **Outputs:** all 42 programs print the same results with 0.5.7, with `speed-joined`, in the plain form and in C (`--quick`, then the warm-up run at full size).

## Times and instructions

- Times: `bench/compare.py --no-builds --languages Dovy,C` with 0.5.7 as `--dovy-before`, so the three run in the same rounds. Median, wall time with start-up. Nine rounds; 31 for `mapreduce`; 41 for the programs that had been repeated before or were over 3% slower at nine. The Rounds column says which. On `d7e9031` five programs also ran 101 rounds (nbody 1.118, interpreter 1.030, int-sum 0.944, raytracer 0.885, parcels 1.007). The Rounds column says which.
- Instructions: `valgrind --tool=callgrind` (Ir), the same binaries, the same sizes, in millions. Programs with tasks or threads (`channels`, `mapreduce`, `matmul_fiber`) were counted alone: their count rises when the machine is busy. `tasks` and `parcels` have no count: valgrind stops with "VG_N_SEGMENTS is too low" on their fiber stacks.
- Functions changed: how many functions of the program differ between the two compilers, with addresses taken out (`objdump -d`, jump targets and data addresses removed, padding ignored). The whole `.text` differs for all 42 programs, because 16 to 56 functions of the runtime changed. So the column counts the program's own functions; "no" means the program's own code is the same.
- **This machine is noisy.** A program runs at one of two speeds, about 25% apart, and changes between them from run to run (C's `fannkuch` alone: best 0.169 s, median 0.211 s over 25 runs). The middle half of the runs lies 10 to 30% apart for most programs. With 41 rounds a ratio is still uncertain by about 5%. Read a time ratio between 0.95 and 1.05 as "level". The instruction counts do not move.

| Program | Rounds | Dovy 0.5.7, ms | Dovy now, ms | C, ms | now / 0.5.7 | now / C | Instructions 0.5.7, M | now, M | C, M | Instr. now / 0.5.7 | Functions changed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| nbody | 41 | 150 | 168 | 160 | 1.121 | 1.051 | 655 | 640 | 535 | 0.977 | 2 of 2 |
| spectral-norm | 41 | 223 | 224 | 223 | 1.004 | 1.008 | 1,715 | 1,714 | 1,173 | 1.000 | 2 of 3 |
| binary-trees | 41 | 396 | 413 | 323 | 1.043 | 1.277 | 5,915 | 4,314 | 2,806 | 0.729 | 4 of 4 |
| dot | 41 | 254 | 263 | 265 | 1.035 | 0.991 | 370 | 370 | 299 | 1.000 | 1 of 1 |
| fft | 9 | 90.9 | 80.3 | 75.6 | 0.883 | 1.062 | 787 | 413 | 291 | 0.525 | 5 of 5 |
| montecarlo | 41 | 120 | 119 | 119 | 0.992 | 1.004 | 404 | 404 | 414 | 1.000 | 1 of 1 |
| simd-dot | 41 | 133 | 133 | 133 | 1.004 | 1.000 | 226 | 226 | 160 | 1.000 | 1 of 1 |
| quantized-dot | 41 | 12.8 | 12.9 | 12.7 | 1.007 | 1.016 | 127 | 127 | 122 | 1.000 | 1 of 1 |
| simd-clamp | 9 | 97.1 | 93.2 | 118 | 0.959 | 0.791 | 1,010 | 969 | 457 | 0.959 | 1 of 1 |
| hashmap | 41 | 98.5 | 89.5 | 76.9 | 0.909 | 1.164 | 278 | 244 | 97 | 0.877 | 60 of 60 |
| words | 41 | 28.4 | 27.0 | 27.1 | 0.949 | 0.994 | 258 | 247 | 146 | 0.959 | 85 of 117 |
| regex | 41 | 65.5 | 62.2 | 237 | 0.950 | 0.262 | 780 | 722 | 3,813 | 0.926 | 215 of 255 |
| fannkuch | 41 | 194 | 195 | 211 | 1.006 | 0.924 | 1,360 | 1,364 | 1,079 | 1.003 | 1 of 1 |
| levenshtein | 9 | 155 | 141 | 136 | 0.914 | 1.036 | 1,700 | 1,187 | 1,043 | 0.698 | 7 of 7 |
| matmul | 9 | 28.7 | 25.9 | 30.9 | 0.903 | 0.841 | 118 | 101 | 78 | 0.860 | 1 of 1 |
| stencil | 9 | 46.4 | 42.7 | 43.9 | 0.919 | 0.971 | 178 | 117 | 134 | 0.657 | 7 of 7 |
| format | 9 | 34.9 | 23.5 | 25.3 | 0.674 | 0.928 | 521 | 317 | 182 | 0.609 | 6 of 6 |
| append | 9 | 40.8 | 21.6 | 24.1 | 0.530 | 0.898 | 561 | 241 | 204 | 0.430 | 6 of 6 |
| sort | 41 | 43.5 | 47.8 | 44.7 | 1.098 | 1.070 | 288 | 281 | 140 | 0.976 | 31 of 41 |
| dispatch | 41 | 75.9 | 77.8 | 73.8 | 1.025 | 1.055 | 148 | 148 | 132 | 1.000 | 1 of 1 |
| pipeline | 41 | 37.0 | 37.4 | 30.8 | 1.011 | 1.215 | 129 | 145 | 76 | 1.126 | 1 of 1 |
| channels | 9 | 47.7 | 41.4 | 213 | 0.867 | 0.194 | 322 | 406 | 79 | 1.262 | 21 of 31 |
| knucleotide | 9 | 103 | 101 | 86.3 | 0.982 | 1.170 | 791 | 705 | 232 | 0.890 | 52 of 72 |
| saxpy | 41 | 138 | 133 | 137 | 0.960 | 0.970 | 276 | 216 | 216 | 0.781 | 1 of 1 |
| int-sum | 41 | 376 | 355 | 340 | 0.945 | 1.045 | 1,245 | 1,277 | 451 | 1.026 | 1 of 1 |
| interpreter | 41 | 195 | 195 | 222 | 1.004 | 0.878 | 2,361 | 2,329 | 2,203 | 0.986 | 144 of 183 |
| raytracer | 41 | 66.1 | 66.4 | 78.7 | 1.004 | 0.844 | 820 | 818 | 656 | 0.997 | 4 of 7 |
| logs | 41 | 118 | 103 | 100 | 0.874 | 1.028 | 1,420 | 1,273 | 802 | 0.896 | 143 of 177 |
| json | 41 | 182 | 155 | 138 | 0.852 | 1.128 | 1,970 | 1,729 | 981 | 0.878 | 47 of 58 |
| graph | 41 | 506 | 460 | 450 | 0.909 | 1.022 | 1,453 | 1,097 | 888 | 0.755 | 5 of 8 |
| tasks | 9 | 1,043 | 366 | 307 | 0.351 | 1.191 |  |  | 726 |  | 15 of 24 |
| mapreduce | 31 | 224 | 224 | 224 | 0.999 | 1.003 | 10,313 | 10,310 | 7,034 | 1.000 | 57 of 90 |
| inventory | 9 | 1,161 | 1,016 | 820 | 0.875 | 1.238 | 3,141 | 2,820 | 1,835 | 0.898 | 160 of 221 |
| parcels | 41 | 1,021 | 683 | 412 | 0.669 | 1.657 |  |  | 3,202 |  | 991 of 1295 |
| richards | 41 | 1,394 | 998 | 745 | 0.716 | 1.340 | 23,046 | 13,903 | 5,890 | 0.603 | 10 of 18 |
| deltablue | 41 | 561 | 511 | 525 | 0.911 | 0.973 | 8,992 | 7,131 | 3,166 | 0.793 | 88 of 141 |
| havlak | 9 | 473 | 437 | 356 | 0.924 | 1.230 | 7,111 | 5,814 | 3,751 | 0.818 | 42 of 72 |
| cd | 9 | 668 | 567 | 576 | 0.849 | 0.985 | 9,818 | 7,877 | 4,887 | 0.802 | 75 of 125 |

Geometric means. First column below 1: faster than 0.5.7. Second column above 1: slower than C.

| | now / 0.5.7 | now / C | 0.5.7 / C | Instructions, now / 0.5.7 |
|---|---|---|---|---|
| All 38 (38) | 0.894 | 0.963 | 1.077 | 0.862 |
| 25 kernels (25) | 0.938 | 0.900 | 0.959 | 0.867 |
| 13 whole programs (13) | 0.816 | 1.099 | 1.346 | 0.849 |

The four forms of `matmul` exist in Dovy and C only. They are not in the means:

| Program | Rounds | Dovy 0.5.7, ms | Dovy now, ms | C, ms | now / 0.5.7 | now / C | Instructions 0.5.7, M | now, M | C, M | Instr. now / 0.5.7 | Functions changed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| matmul_while | 41 | 33.4 | 31.8 | 37.4 | 0.953 | 0.851 | 146 | 129 | 127 | 0.880 | 1 of 1 |
| matmul_helper | 9 | 36.5 | 31.7 | 37.8 | 0.869 | 0.838 | 146 | 128 | 127 | 0.875 | 1 of 1 |
| matmul_value | 41 | 34.0 | 33.0 | 46.3 | 0.971 | 0.712 | 142 | 131 | 127 | 0.923 | 1 of 1 |
| matmul_fiber | 41 | 35.2 | 34.8 | 37.3 | 0.989 | 0.933 | 153 | 128 | 127 | 0.840 | 5 of 6 |

## Slower than 0.5.7

Found by instruction count, which does not move, then by time. Each cause was found by building the compiler at every join of the first-parent line, then at the commits inside the lane. The count after each join, for every program, is in [the results page](2026-12-31-speed-joined-linux-x64.md#instructions-after-each-join) and in `bench/results/2026-12-31-speed-joined-steps-linux-x64.json`.

State on `72e9c071b`, 41 rounds: `nbody` 1.12 (in pairs 1.118); `sort` **1.10** (in pairs 1.134, best runs 1.077); `binary-trees` 1.04; `dot` 1.03 (in pairs 1.032, same instructions); `pipeline` and `dispatch` level. `sort` has now been measured four times on the release's code: 1.12 (`e43669aaa`), 1.00, 1.08 and 1.10. Three of four are 8 to 12% slower, with 2.4% fewer instructions than 0.5.7: take it as a loss of about 8%, whose cause is not in the count of instructions and was not found.

The same code measured twice, an hour apart, with a restart of the machine between (41 rounds each, first then second): `nbody` 1.12 and 1.12; `binary-trees` 1.05 and 1.04; `pipeline` 1.09 and 1.01; `sort` 1.00 and 1.08; `dispatch` 1.03 and 1.04. So `nbody` and `binary-trees` hold, and `pipeline`, `sort` and `dispatch` move by up to 8% with nothing changed: a time ratio of these three under 1.10 is not a finding on this machine.

State on `9f8d6a0d9`, 41 rounds each: `nbody` 1.12 (in pairs 1.134, best runs 1.118); `pipeline` 1.09 at the median and in pairs, 1.01 at the best runs, with the 12.6% more instructions of `f2789e36b`; `binary-trees` 1.05 (in pairs 1.045, best runs 1.052) with 27% fewer instructions; `sort` level again here (it was 1.12 on `e43669aaa` in the release's first pass: it moves with the place of its code). `channels` counts 406.6 M instructions, 7.6% more than on `80da1cc` and 26% more than 0.5.7, in less time than 0.5.7. `spectral-norm`, `saxpy` and `graph` were 1.04 at nine rounds and are level at 41.

State on `80da1cc`, 41 rounds each:

- `nbody` 1.12 (in pairs 1.116, middle half 1.074 to 1.130), 640.4 M instructions: as before, lane 7's `1851740`.
- `pipeline` **+12.6% instructions** (128.8 M to 145.1 M), about 3% more time. Join: `main` (`fdd0b9e`, main at `590ac4243`). Commit: `f2789e36b` "Every empty list has a block: reading a list no longer looks for a missing one" (128.8 M at `a2137b331`, the commit before it; 145.1 M at it). The same commit gives `richards` -14% and `sort` -2.4%. Timed alone, 61 rounds in turn, builds of the joins before and after: 36.9 ms and 38.0 ms at the median, 29.3 and 30.3 at the best run.
- `dispatch` 1.05 and `sort` 1.04 in the table are **not confirmed**. `dispatch`'s code changes at lane 10's second join (`d70ea2d`), `sort`'s there and at `main`'s join. Built again in another folder and timed in turn over 61 rounds, 0.5.7 and the joins before and after: `dispatch` 75.2, 75.2, 74.7, 74.6 ms (best 58.4, 59.1, 58.4, 58.4); `sort` 47.1, 46.7, 45.1, 44.9 ms. So with the same code at another place in memory the loss is gone: it is placement, not the join.
- `binary-trees` 1.04 (in pairs 1.037, middle half 0.960 to 1.131) although it runs 27% fewer instructions than 0.5.7. Worth a look: less work, no less time.
- `interpreter` is repaired: 2,329 M instructions, 1.4% below 0.5.7, time 0.97. `int-sum` still +2.6% instructions, time level.
- From lane 11's first join (`2cab067`): `channels` +17% instructions (322.2 M to 377.9 M, counted alone) in 0.77 of the time.
- Gains against 0.5.7 in instructions: `richards` -40%, `binary-trees` -27%, `havlak` -18%, `deltablue` -21%, `graph` -25%, `hashmap` -12%; `tasks` takes about 0.37 of its time.

What was found on the earlier tips:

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
| nbody | 1.8 | 1.0 | 2.2 |
| spectral-norm | 3.9 | 2.7 | 5.0 |
| binary-trees | 3.1 | 4.7 | 6.8 |
| dot | 5.6 | 6.9 | 5.7 |
| fft | 4.4 | 3.8 | 0.7 |
| montecarlo | 10.7 | 19.0 | 6.9 |
| simd-dot | 6.7 | 4.1 | 6.0 |
| quantized-dot | 3.1 | 4.7 | 3.4 |
| simd-clamp | 7.1 | 26.8 | 3.4 |
| hashmap | 11.3 | 7.2 | 21.9 |
| words | 5.3 | 7.2 | 5.7 |
| regex | 3.3 | 6.9 | 5.0 |
| fannkuch | 4.2 | 4.0 | 3.1 |
| levenshtein | 2.8 | 7.3 | 11.7 |
| matmul | 25.2 | 11.0 | 12.1 |
| stencil | 3.8 | 3.8 | 5.5 |
| format | 19.4 | 16.0 | 7.6 |
| append | 2.3 | 4.2 | 2.5 |
| sort | 6.9 | 14.2 | 10.0 |
| dispatch | 2.6 | 7.2 | 4.3 |
| pipeline | 3.4 | 2.1 | 2.4 |
| channels | 3.4 | 4.3 | 6.0 |
| knucleotide | 2.6 | 5.7 | 18.9 |
| saxpy | 5.4 | 3.5 | 4.4 |
| int-sum | 12.8 | 5.3 | 5.0 |
| interpreter | 9.0 | 5.4 | 5.3 |
| raytracer | 5.3 | 2.5 | 5.0 |
| logs | 4.8 | 2.0 | 10.5 |
| json | 5.9 | 4.2 | 5.6 |
| graph | 7.3 | 2.8 | 7.2 |
| tasks | 41.1 | 11.4 | 11.1 |
| mapreduce | 2.6 | 3.0 | 3.8 |
| inventory | 11.3 | 9.6 | 5.1 |
| parcels | 18.2 | 7.5 | 6.5 |
| richards | 12.2 | 12.5 | 6.4 |
| deltablue | 4.3 | 3.4 | 3.5 |
| havlak | 2.5 | 2.6 | 5.4 |
| cd | 1.3 | 2.6 | 4.8 |
| matmul_while | 9.6 | 6.1 | 6.4 |
| matmul_helper | 8.6 | 10.7 | 6.3 |
| matmul_value | 14.6 | 12.4 | 7.4 |
| matmul_fiber | 9.5 | 18.6 | 14.1 |
