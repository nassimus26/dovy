# Nine programs of `speed-full` against Dovy 0.5.7 and C, and the sizes of the release builds

Measured on 2027-01-01 (UTC), 23:51 to 23:57, Linux x86-64, Intel Xeon Processor, 4 cores, a shared cloud machine up since 21:50:11, nothing else running.

- **New:** `speed-full` at `05a56d791`. **Before:** 0.5.7 at the tag `v0.5.7` (`6642826f3`). Both compilers built on this machine, clang 23.1.7, rustc 1.101.0.
- `05a56d791` gives the same machine code as `2c691d099`, the commit of the twelve-language table, in all 42 programs: no function of a program differs, and one function of the runtime does. So that table holds for `05a56d791`.
- `bench/compare.py --runs 31 --languages Dovy,C` with 0.5.7 as `--dovy-before`: the three run in the same rounds. Instructions: `valgrind --tool=callgrind`; `tasks` cannot be counted.

## Times and instructions

| Program | Dovy 0.5.7, ms | Dovy 05a56d791, ms | C, ms | new / 0.5.7, median | in pairs | best runs | new / C | Instructions 0.5.7, M | new, M | C, M | Own functions changed |
|---|---|---|---|---|---|---|---|---|---|---|---|
| binary-trees | 365.1 | 364.7 | 270.5 | 0.999 | 0.998 | 0.991 | 1.348 | 4,313.7 | 4,313.7 | 2,806.1 | 0 of 5 |
| simd-clamp | 61.0 | 60.1 | 71.8 | 0.985 | 0.985 | 0.999 | 0.836 | 968.8 | 518.8 | 456.6 | 1 of 1 |
| words | 23.2 | 22.4 | 22.8 | 0.965 | 0.996 | 0.971 | 0.982 | 245.0 | 239.1 | 146.0 | 29 of 112 |
| stencil | 34.2 | 34.3 | 35.7 | 1.004 | 1.009 | 1.003 | 0.960 | 116.8 | 116.8 | 134.2 | 0 of 4 |
| json | 129.9 | 128.7 | 116.9 | 0.991 | 0.993 | 1.033 | 1.101 | 1,729.2 | 1,674.8 | 980.7 | 18 of 54 |
| tasks | 265.0 | 257.6 | 251.3 | 0.972 | 0.973 | 0.966 | 1.025 | not counted | not counted | not counted | 5 of 22 |
| inventory | 881.1 | 934.8 | 759.2 | 1.061 | 1.006 | 1.031 | 1.231 | 2,797.6 | 2,731.2 | 1,817.9 | 32 of 222 |
| matmul_value | 24.0 | 24.8 | 28.6 | 1.033 | 1.003 | 1.016 | 0.866 | 130.6 | 130.7 | 127.4 | 1 of 1 |
| deltablue | 433.4 | 426.9 | 445.2 | 0.985 | 0.993 | 1.004 | 0.959 | 7,115.0 | 7,115.0 | 3,165.5 | 14 of 133 |

None of the nine is more than 3% slower than 0.5.7 in pairs of the same round. `inventory` (1.06 at the median, 1.01 in pairs, 1.03 at the best runs) and `matmul_value` (1.03, 1.00, 1.02) spread widely in this run; both run as many instructions as before or fewer. `simd-clamp` runs 46% fewer instructions at the same time. No commit was looked for, since no loss was found.

## Sizes of the release builds

All 42 programs, best forms, `dovy build --release --cpu x86-64-v3`. Together: 17,446,208 bytes with 0.5.7, 17,261,624 with `05a56d791` (-1.1%).

| Program | File 0.5.7, bytes | File new, bytes | Change | Code and data 0.5.7 | new |
|---|---|---|---|---|---|
| append | 300,360 | 305,760 | +1.8% | 242,064 | 246,110 |
| binary-trees | 299,928 | 305,384 | +1.8% | 241,760 | 246,006 |
| cd | 436,000 | 432,976 | -0.7% | 317,223 | 321,333 |
| channels | 367,424 | 367,072 | -0.1% | 291,253 | 292,805 |
| deltablue | 425,408 | 422,408 | -0.7% | 300,345 | 304,471 |
| dispatch | 327,872 | 333,272 | +1.6% | 264,329 | 268,303 |
| dot | 318,888 | 324,344 | +1.7% | 261,457 | 265,711 |
| fannkuch | 303,760 | 309,216 | +1.8% | 244,525 | 248,795 |
| fft | 333,296 | 338,624 | +1.6% | 269,921 | 274,215 |
| format | 318,440 | 319,664 | +0.4% | 252,433 | 256,319 |
| graph | 324,576 | 325,720 | +0.4% | 253,965 | 257,635 |
| hashmap | 327,152 | 328,504 | +0.4% | 252,221 | 256,491 |
| havlak | 371,736 | 377,064 | +1.4% | 282,293 | 286,507 |
| int-sum | 299,352 | 304,800 | +1.8% | 241,081 | 245,351 |
| interpreter | 500,536 | 489,552 | -2.2% | 337,629 | 341,771 |
| inventory | 704,912 | 686,448 | -2.6% | 416,350 | 421,476 |
| json | 391,992 | 393,024 | +0.3% | 293,753 | 296,455 |
| knucleotide | 379,656 | 384,968 | +1.4% | 272,421 | 276,595 |
| levenshtein | 314,664 | 320,208 | +1.8% | 251,769 | 257,639 |
| logs | 606,016 | 613,640 | +1.3% | 388,374 | 405,908 |
| mapreduce | 457,872 | 448,840 | -2.0% | 314,267 | 313,739 |
| matmul | 304,192 | 309,648 | +1.8% | 245,041 | 249,311 |
| matmul_fiber | 322,888 | 331,968 | +2.8% | 264,983 | 267,647 |
| matmul_helper | 304,208 | 309,664 | +1.8% | 245,057 | 249,327 |
| matmul_value | 304,376 | 309,864 | +1.8% | 244,973 | 249,243 |
| matmul_while | 304,184 | 309,640 | +1.8% | 245,089 | 249,359 |
| montecarlo | 313,936 | 319,384 | +1.7% | 256,416 | 260,670 |
| nbody | 328,648 | 334,104 | +1.7% | 265,529 | 269,783 |
| parcels | 2,264,408 | 1,984,248 | -12.4% | 1,115,806 | 1,061,006 |
| pipeline | 300,344 | 305,016 | +1.6% | 241,649 | 245,239 |
| quantized-dot | 300,328 | 305,776 | +1.8% | 241,929 | 246,199 |
| raytracer | 334,064 | 343,632 | +2.9% | 270,313 | 274,639 |
| regex | 720,720 | 701,624 | -2.6% | 468,349 | 471,779 |
| richards | 368,960 | 374,152 | +1.4% | 287,345 | 291,119 |
| saxpy | 327,664 | 333,120 | +1.7% | 264,593 | 268,847 |
| simd-clamp | 327,664 | 328,760 | +0.3% | 262,577 | 266,399 |
| simd-dot | 318,944 | 324,400 | +1.7% | 260,585 | 264,847 |
| sort | 375,072 | 381,544 | +1.7% | 283,853 | 287,643 |
| spectral-norm | 328,296 | 333,752 | +1.7% | 264,325 | 268,579 |
| stencil | 328,184 | 333,640 | +1.7% | 266,785 | 271,039 |
| tasks | 367,264 | 366,880 | -0.1% | 292,685 | 294,149 |
| words | 492,024 | 489,320 | -0.5% | 366,013 | 368,467 |
