# Speed of `speed-joined` against 0.5.7 and C

In progress. This file is filled step by step by the measuring session of lane 13.

- Commit measured: `b2f15321f` (`origin/speed-joined` on 2026-12-31, 16:44 UTC). Before: 0.5.7 at `c1ca1edb8`.
- Machine: Linux x86-64, Intel Xeon Processor @ 2.10GHz, 4 cores, 15 GB, up since 2026-12-31 16:43:48 UTC.
- Toolchains: clang 23.1.7 (conda-forge, through `bench-env.sh`), rustc 1.101.0.
- Joins on the first-parent line, in order: lane8-shared-tasks, lane9-ui-finish, lane4-library, lane3-list-values, lane2-text, lane5-modern-db-cache, lane6-modern-stream-ui, lane1-numbers.

## Step 2: outputs

`compare.py --quick`, Dovy and C, both compilers: all 42 programs (the 38 of the report and the 4 `matmul_*` forms) print the same results with 0.5.7, with `speed-joined`, in the plain form and in C. Nothing differs.

## Step 3: the run

Running.
