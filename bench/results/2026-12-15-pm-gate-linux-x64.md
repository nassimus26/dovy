# Benchmark gates after the day's work on the four misses, 2026-12-15 (evening)

Shared cloud machine, 4 cores, Linux x86-64, not a quiet gate machine: times move by 10% and more between runs, so read the ratios, not the seconds. `dovy` is the Rust-written compiler built from main 259b1255 (`cargo build --release`); the run is `dovy bench-gate` over the 37 programs of `bench/manifest.toml`, with the C references built and timed again. The saved times are `2026-12-15-pm-gate-linux-x64.json`.

Against the morning's run (`2026-12-15-gate-linux-x64.json`): `levenshtein` went from 1.85x to 1.47x and meets its target, `tasks` from about 65x to 3.06x, `inventory` from 2.1x to 1.68x, `graph` from 2.3x to 1.64x in this run and 1.38x when measured alone right after it (2.99 s against 2.17 s: the C reference's time moved, Dovy's did not). The apps suite's mean went from 2.1x to 1.35x against a target of 1.1x. Left to do: `tasks`, `inventory`, and `graph` on a quiet machine.

| program | suite | dovy s | C s | ratio to C | verdict |
|---|---|---:|---:|---:|---|
| nbody | general | 0.1989 | 0.2056 | 0.97x | meets |
| spectral-norm | general | 0.1676 | 0.1704 | 0.98x | meets |
| binary-trees | general | 0.7625 | 1.0177 | 0.75x | meets |
| dot | numeric | 0.1249 | 0.1227 | 1.02x | meets |
| fft | numeric | 0.9500 | 1.0790 | 0.88x | meets |
| montecarlo | numeric | 0.4953 | 0.4999 | 0.99x | meets |
| simd-dot | simd | 0.0922 | 0.0917 | 1.01x | meets |
| quantized-dot | simd | 0.1705 | 0.1881 | 0.91x | meets |
| simd-clamp | simd | 0.0505 | 0.0655 | 0.77x | meets |
| hashmap | general | 0.3802 | 0.3369 | 1.13x | meets |
| words | general | 0.1868 | 0.1522 | 1.23x | meets |
| regex | general | 0.4631 | 0.9947 | 0.47x | meets |
| fannkuch | general | 0.1667 | 0.1910 | 0.87x | meets |
| levenshtein | general | 0.3371 | 0.2294 | 1.47x | meets |
| matmul | general | 0.1553 | 0.1647 | 0.94x | meets |
| stencil | general | 0.0481 | 0.0523 | 0.92x | meets |
| format | general | 0.1164 | 0.1201 | 0.97x | meets |
| append | general | 0.0871 | 0.0838 | 1.04x | meets |
| sort | general | 0.1396 | 0.3658 | 0.38x | meets |
| dispatch | general | 0.2135 | 0.2281 | 0.94x | meets |
| pipeline | general | 0.1927 | 0.1442 | 1.34x | meets |
| channels | general | 0.1821 | 1.3021 | 0.14x | meets |
| knucleotide | general | 0.4417 | 0.3825 | 1.15x | meets |
| saxpy | autovec | 0.0638 | 0.0628 | 1.01x | meets |
| int-sum | autovec | 0.1509 | 0.1474 | 1.02x | meets |
| interpreter | apps | 0.6310 | 0.6485 | 0.97x | meets |
| raytracer | apps | 0.5504 | 0.6476 | 0.85x | meets |
| logs | apps | 1.1671 | 0.9501 | 1.23x | meets |
| json | apps | 1.1072 | 0.9018 | 1.23x | meets |
| graph | apps | 2.9723 | 1.8106 | 1.64x | misses |
| tasks | apps | 1.6548 | 0.5401 | 3.06x | misses |
| mapreduce | apps | 0.4844 | 0.4730 | 1.02x | meets |
| inventory | apps | 4.0772 | 2.4202 | 1.68x | misses |
| matmul_while | forms | 0.2173 | 0.2175 | 1.00x | meets |
| matmul_helper | forms | 0.2028 | 0.2412 | 0.84x | meets |
| matmul_value | forms | 0.2038 | 0.2076 | 0.98x | meets |
| matmul_fiber | forms | 0.2555 | 0.2080 | 1.23x | meets |

| suite | geometric mean | target | verdict |
|---|---:|---:|---|
| apps | 1.35x | 1.10x | missed |
| autovec | 1.02x | 1.05x | met |
| forms | 1.00x | 1.10x | met |
| general | 0.83x | 1.10x | met |
| numeric | 0.96x | 1.05x | met |
| simd | 0.89x | 1.05x | met |
