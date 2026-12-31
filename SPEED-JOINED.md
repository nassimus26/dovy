# Speed of `speed-joined` against 0.5.7 and C

In progress. This file is filled step by step by the measuring session of lane 13.

- Commit measured: `b2f15321f` (`origin/speed-joined` on 2026-12-31, 16:44 UTC). Before: 0.5.7 at `c1ca1edb8`.
- Machine: Linux x86-64, Intel Xeon Processor @ 2.10GHz, 4 cores, 15 GB, up since 2026-12-31 16:43:48 UTC.
- Toolchains: clang 23.1.7 (conda-forge, through `bench-env.sh`), rustc 1.101.0.
- Joins on the first-parent line, in order: lane8-shared-tasks, lane9-ui-finish, lane4-library, lane3-list-values, lane2-text, lane5-modern-db-cache, lane6-modern-stream-ui, lane1-numbers.

## Step 2: outputs

`compare.py --quick`, Dovy and C, both compilers: all 42 programs (the 38 of the report and the 4 `matmul_*` forms) print the same results with 0.5.7, with `speed-joined`, in the plain form and in C. Nothing differs.

## Step 3: the run

Nine rounds (31 for `mapreduce`), 16:58 to 17:10 UTC, no restart. Full table: [bench/results/2026-12-31-speed-joined-linux-x64.md](bench/results/2026-12-31-speed-joined-linux-x64.md).

| | now / 0.5.7 | now / C | 0.5.7 / C | Instructions, now / 0.5.7 |
|---|---|---|---|---|
| All 38 (38) | 0.913 | 1.013 | 1.110 | |
| 25 kernels (25) | 0.929 | 0.902 | 0.971 | |
| 13 whole programs (13) | 0.882 | 1.267 | 1.437 | |

The machine is noisy (spreads of 10 to 40% inside nine rounds), so single rows wait for the instruction counts and the longer runs. Over 3% slower at the median of nine rounds: raytracer 1.44, binary-trees 1.16, richards 1.09, montecarlo 1.06, fannkuch 1.04 (and the forms matmul_fiber 1.15, matmul_while 1.10, matmul_value 1.05). These are being repeated with 41 rounds.

## Steps 4 to 6

In progress.
