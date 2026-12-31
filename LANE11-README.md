# Lane 11: language speed, the runtime and the standard library

**Target 0.88 (new over old, geometric mean): not reached. This lane changed no code.** The owner ended it after the survey, before the first
repair.

| Figure, against `origin/perf-base` (5e66db811) | Result |
|---|---|
| Instructions, the 51 programs as `bench/compare.py` measures them (the best form where there is one) | **0.971** |
| Instructions, all 69 files (plain forms too) | 0.975 |
| Sum of the instructions of the 69 files | 6,484 M to 6,366 M, 0.982 |
| Wall time and peak memory | not measured |

The whole gain is the work of `lane2-text` (1e33ee9e8), on which this branch stands. Most of it is in `append` (0.45) and `format` (0.65);
`logs`, `json`, `inventory` and `map` gain 4 to 6%. The numeric programs do not move.

## What the survey says about the target

- If every instruction of the runtime and of the C library outside the program's own functions cost nothing, the 51 programs would run at 0.80
  of this branch, 0.78 of the base. To get from 0.971 to 0.88 takes 0.906 of this branch, which is about 45% of all that work removed (on the
  logarithmic scale of the mean).
- About half of the programs spend under 5% there. Their cost is in the code the compiler generates, the other lane's part.
- 0.88 with the runtime alone is therefore unlikely. It needs the generated code too.

## How it was counted

callgrind, release builds with `--cpu x86-64-v3` as `bench/compare.py` makes them, at the reduced sizes of the last table; clang 18.1.3 and
rustc 1.100.1 with the flags of `compare.py` (C with `-g1` added). An empty Dovy program runs 0.36 M instructions, nearly all in the dynamic loader.

- `tasks`, `mapreduce`, `spawn`, `channels`, `concurrent-map` and `parcels` use threads and vary from run to run, single runs of `mapreduce` by
  up to 28%. Their figures are the median of three runs. For `tasks` on this branch it is a single run, because valgrind ran out of
  segments. The 2% more shown for `tasks` and `parcels` is within that variation.
- The outputs of the base and of this branch are equal in all 69 files. The C and Rust outputs were not compared here.
- Only work in functions of its own is seen. What is inlined in the program (Dovy's `List.add`, most of Rust's library) counts as the program.

## The survey

Groups, over the 51 measured programs without `tls-handshake` (98% of it is libcrypto). C and Rust are their best forms; Rust has no version of 14
programs, so its column covers fewer. A group is found by the names of the functions, so its edges are approximate.

| Work, outside the program's own functions | Dovy, M instructions | Programs where it is over 1% | C, M | Rust, M |
|---|---:|---:|---:|---:|
| locks, fibers and scheduling | 234.7 | 6 | 12.6 | 0.1 |
| release of objects and blocks | 98.7 | 14 | 30.6 | 23.8 |
| numbers written | 67.2 | 9 | 132.7 | 53.0 |
| growth of lists | 60.0 | 11 | 0.0 | 8.9 |
| copies of bytes (memcpy, memmove) | 42.4 | 19 | 46.0 | 70.5 |
| texts joined and appended | 34.4 | 6 | 0.0 | 0.0 |
| comparison and hash of texts | 30.0 | 5 | 12.9 | 0.5 |
| other runtime and libc | 24.4 | 7 |  |  |
| texts cut and searched | 15.5 | 6 | 16.1 | 0.1 |
| allocation | 14.8 | 3 | 69.2 | 103.7 |
| clearing and comparing bytes | 13.1 | 7 | 17.6 | 8.5 |
| case and ASCII tests | 12.0 | 1 | 0.0 | 0.0 |
| start-up (dynamic loader, hash seed) | 7.9 | 5 | 6.0 | 5.5 |
| retain | 4.8 | 1 | 0.0 | 0.0 |

| Function | M instructions, all 69 files | Files where it is over 0.5% |
|---|---:|---:|
| `__memcpy_avx_unaligned_erms` | 66.4 | 35 |
| `dovy_rt_preempt_poll` | 64.2 | 5 |
| `dovy_rt_list_reserve` | 63.5 | 14 |
| `free_alone` | 58.6 | 11 |
| `dovy_rt_append_int` | 56.3 | 8 |
| `dovy_rt_fmt_i64_in` | 52.3 | 10 |
| `dovy_rt_concat_grow4` | 50.7 | 1 |
| `dovy_rt_split_into` | 50.1 | 3 |
| `release_rest` | 37.8 | 12 |
| `dovy_rt_hash_str` | 29.3 | 6 |
| `dovy_rt_release` | 28.4 | 13 |
| `dovy_rt_monitor_exit` | 28.3 | 4 |
| `__memset_avx2_unaligned_erms` | 21.9 | 12 |
| `dovy_rt_concat` | 21.1 | 8 |
| `destroy_one` | 19.2 | 8 |
| `joined::<4>::{closure#1}` | 17.5 | 2 |
| `pool::realloc` | 16.2 | 6 |
| `new_str::<<Str>::piece::{closure#0}>` | 13.4 | 4 |
| `dovy_rt_monitor_enter` | 13.2 | 5 |
| `reserve_more` | 12.7 | 7 |
| `fiber::monitor_wait` | 11.1 | 5 |
| `dovy_rt_fiber_start` | 10.6 | 2 |
| `dovy_rt_append_text_to` | 10.5 | 6 |
| `dovy_rt_str_eq` | 9.9 | 8 |
| `dovy_rt_str_slice` | 9.5 | 6 |
| `dovy_rt_concat4` | 9.2 | 2 |

## Costs left, none repaired

In the order in which a next session could take them. The remedies are ideas, not tried.

1. **Release of objects and blocks** (99 M, C 31 M): `free_alone`, `release_rest`, `dovy_rt_release`, `destroy_one`. When and in what order
   objects are released belongs to another lane; the path that gives a block back is allocation.
2. **Growth of lists** (60 M): `dovy_rt_list_reserve`, 14 files. Lists grow by half each time.
3. **Numbers written** (67 M): `append_int` and `fmt_i64_in`. C spends 133 M, but some of its programs use `printf`.
4. **Texts**: `concat_grow4` (one program, plain `append`), `split_into` (3), `hash_str` (6). Short texts could be hashed and compared in place.
5. **`List.add` emitted in place** costs 10 to 11 instructions for each element: the test that the list has one holder (4), the capacity test (2), the
   length read, the store, and the length written. Most numeric programs fill their lists this way. One test for a whole loop would spare about half.
6. **Copies in `matmul`** (12 to 17%) are lists that grow below 1 MiB. Above it the block is remapped without a copy, so at the real sizes
   this should be small. It was not measured there.
7. **Locks and fibers** (235 M, 6 programs): `preempt_poll` is about 30% of `tasks`, a program another team has.

The runtime as bitcode: rustc here has LLVM 23.1.5 and the clang that builds programs is 18.1.3. An older LLVM generally cannot read the bitcode
of a newer one, so it would need tools of matching versions. Functions that read thread-local data must not be inlined where a fiber
can change threads.

## Not finished

- **The commit behind the 2.6% on `logs` and 1.7% on `json`: not found.** Suspects were 6f4bb0d, e1c04f8 and 23bd377. Compilers without each one
  were being built when the lane ended, and none was measured. e1c04f8 does not revert cleanly: 7b55b87 changes the same lines.
- No repair, no conformance program, no selfhost test and no build-time measurement was run. There was no change to test.

## Every program

A program with a best form has two lines; C and Rust stand beside the measured one. "Runtime and libc" leaves out locks and fibers.

| Program | Size | Base, M | Branch, M | Ratio | C, M | Rust, M | Runtime and libc, % |
|---|---:|---:|---:|---:|---:|---:|---:|
| nbody, plain | 200000 | 97.0 | 97.0 | 1.000 |  |  | 0.2 |
| nbody | 200000 | 26.4 | 26.4 | 1.001 | 21.2 | 23.5 | 0.8 |
| spectral-norm, plain | 400 | 91.7 | 91.7 | 1.000 |  |  | 0.2 |
| spectral-norm | 400 | 32.8 | 32.8 | 1.001 | 33.4 | 20.9 | 0.7 |
| binary-trees, plain | 12 | 68.8 | 68.8 | 1.000 |  |  | 2.0 |
| binary-trees | 12 | 58.8 | 58.8 | 1.000 | 27.9 | 33.4 | 0.9 |
| dot, plain | 300000 | 219.9 | 219.9 | 1.000 |  |  | 1.6 |
| dot | 300000 | 49.9 | 49.9 | 1.000 | 43.3 | 49.3 | 0.4 |
| fft, plain | 16384 | 42.9 | 42.9 | 1.000 |  |  | 1.5 |
| fft | 16384 | 51.2 | 51.2 | 1.000 | 20.5 | 18.0 | 1.2 |
| montecarlo | 1500000 | 61.4 | 61.4 | 1.000 | 61.3 | 62.3 | 0.3 |
| simd-dot, plain | 300000 | 137.8 | 137.8 | 1.000 |  |  | 2.9 |
| simd-dot | 300000 | 32.1 | 32.1 | 1.000 | 25.5 | 26.3 | 0.6 |
| quantized-dot, plain | 100000 | 62.4 | 62.4 | 1.000 |  |  | 0.7 |
| quantized-dot | 100000 | 63.5 | 63.5 | 1.000 | 61.9 | 61.0 | 0.3 |
| simd-clamp | 150000 | 67.8 | 67.8 | 1.000 | 35.9 | 26.9 | 0.3 |
| hashmap, plain | 300000 | 54.6 | 54.9 | 1.005 |  |  | 8.3 |
| hashmap | 300000 | 42.7 | 41.4 | 0.969 | 14.9 | 25.0 | 3.0 |
| words | 150000 | 79.7 | 78.3 | 0.983 | 45.9 | 60.8 | 40.7 |
| regex | 10000 | 40.2 | 39.7 | 0.988 | 189.6 |  | 17.3 |
| fannkuch | 9 | 119.4 | 119.4 | 1.000 | 99.5 | 111.8 | 7.0 |
| levenshtein, plain | 100 | 181.9 | 181.9 | 1.000 |  |  | 9.4 |
| levenshtein | 100 | 50.1 | 50.1 | 1.000 | 29.8 | 26.2 | 2.3 |
| matmul, plain | 180 | 9.7 | 9.7 | 1.000 |  |  | 17.6 |
| matmul | 180 | 8.7 | 8.7 | 1.000 | 4.3 | 5.0 | 19.7 |
| stencil | 500 | 20.9 | 21.0 | 1.000 | 16.7 | 13.9 | 2.7 |
| format, plain | 150000 | 168.1 | 165.8 | 0.986 |  |  | 77.2 |
| format | 150000 | 79.2 | 51.6 | 0.651 | 27.2 | 106.5 | 38.0 |
| append, plain | 300000 | 127.1 | 114.8 | 0.904 |  |  | 64.5 |
| append | 300000 | 84.5 | 38.3 | 0.454 | 30.1 | 115.4 | 56.2 |
| sort | 200000 | 60.7 | 60.6 | 1.000 | 28.0 | 86.3 | 6.9 |
| dispatch, plain | 300000 | 63.4 | 63.4 | 1.000 |  |  | 1.9 |
| dispatch | 300000 | 44.5 | 44.5 | 1.000 | 42.1 | 50.0 | 0.5 |
| pipeline | 400000 | 58.5 | 58.5 | 1.000 | 30.4 | 34.6 | 1.6 |
| channels | 40000 | 64.9 | 65.4 | 1.008 | 15.8 | 38.3 | 9.1 |
| knucleotide, plain | 120000 | 139.3 | 138.6 | 0.995 |  |  | 7.1 |
| knucleotide | 120000 | 97.5 | 98.2 | 1.007 | 26.5 | 49.5 | 2.4 |
| saxpy | 250000 | 39.8 | 39.8 | 1.000 | 30.7 | 27.2 | 10.0 |
| int-sum | 150000 | 94.2 | 94.2 | 1.000 | 33.7 | 34.1 | 1.0 |
| interpreter | 1000 | 81.1 | 80.9 | 0.998 | 75.0 | 90.3 | 0.8 |
| raytracer | 160 | 82.7 | 82.7 | 1.000 | 72.4 | 81.7 | 0.2 |
| logs, plain | 20000 | 103.7 | 98.6 | 0.951 |  |  | 62.4 |
| logs | 20000 | 58.2 | 56.0 | 0.962 | 33.2 | 47.0 | 35.2 |
| json, plain | 4000 | 98.8 | 93.7 | 0.949 |  |  | 43.2 |
| json | 4000 | 78.1 | 73.4 | 0.940 | 38.8 | 54.6 | 29.8 |
| graph | 10000 | 41.0 | 41.0 | 1.000 | 23.4 | 26.3 | 3.2 |
| tasks | 20000 | 136.7 | 139.7 | 1.022 | 24.3 | 20.2 | 10.9 |
| mapreduce | 100000 | 531.9 | 530.8 | 0.998 | 357.4 | 380.7 | 0.1 |
| inventory, plain | 60000 | 61.9 | 58.8 | 0.950 |  |  | 32.0 |
| inventory | 60000 | 64.3 | 61.8 | 0.961 | 39.6 | 42.7 | 35.2 |
| matmul_while | 180 | 9.7 | 9.7 | 1.000 | 7.6 |  | 17.7 |
| matmul_helper | 180 | 9.7 | 9.7 | 1.000 | 7.6 |  | 17.6 |
| matmul_value | 180 | 8.5 | 8.5 | 1.000 | 7.6 |  | 12.1 |
| matmul_fiber | 180 | 10.2 | 10.2 | 1.001 | 7.6 |  | 17.2 |
| spawn | 40000 | 71.6 | 67.9 | 0.947 | 36.5 |  | 24.5 |
| switch | 20000 | 38.1 | 37.7 | 0.990 | 2.8 |  | 1.9 |
| json-std | 15000 | 66.8 | 65.5 | 0.980 | 136.5 |  | 31.9 |
| tls-handshake | 6 | 463.1 | 462.4 | 0.999 | 78.8 |  | 99.1 |
| list | 1500000 | 69.7 | 69.7 | 1.000 | 40.2 |  | 1.4 |
| map | 50000 | 78.2 | 74.9 | 0.958 | 130.3 |  | 59.6 |
| set | 200000 | 74.8 | 74.2 | 0.992 | 36.2 |  | 5.5 |
| seq | 4000000 | 73.8 | 73.8 | 1.000 | 82.6 |  | 0.3 |
| concurrent-map | 60000 | 37.2 | 37.2 | 1.000 | 9.6 |  | 34.5 |
| parcels | 4000 | 165.6 | 169.1 | 1.021 | 60.1 | 71.4 | 15.1 |
| richards, plain | 15 | 214.9 | 214.9 | 1.000 |  |  | 0.1 |
| richards | 15 | 173.3 | 173.3 | 1.000 | 45.4 | 68.4 | 0.2 |
| deltablue | 500 | 149.4 | 149.4 | 1.000 | 54.6 | 89.4 | 8.5 |
| havlak | 10 | 42.3 | 42.3 | 1.000 | 23.5 | 40.2 | 18.8 |
| cd | 1 | 495.1 | 495.1 | 1.000 | 245.5 | 281.3 | 16.2 |
