# AI suite against PyTorch, 22 December (night), slow host

Main at 38d61d29 (after the Simd choices and shuffles as whole vectors).
Same method as the evening table: `dovy build --release --cpu native`, Dovy
and its PyTorch original in turn five times per thread count
(`DOVY_THREADS` = `AI_THREADS` = 4, then 1; `seq_train` with
`BENCH_STEPS=20`). Median (range); peak resident memory from `os.wait4`.
Below 1 in the last column, Dovy is faster.

**Do not compare these times with the evening table.** Nothing else ran in
the container, but the host was two to four times slower than in the evening, for
both sides: the evening's own `lm` binary, run again, took 14.0 to 15.3 ms a
step against 5.92 then. The ranges are wide, so a ratio between about 0.85
and 1.2 with overlapping ranges is not a difference.

| Model | Threads | Measure | Dovy | PyTorch | Dovy / PyTorch |
|---|---|---|---|---|---|
| Perceptron | 4 | step, ms | 2.27 (2.17-2.79) | 4.37 (4.00-6.03) | 0.52 |
| Perceptron | 4 | batch inference, ms | 7.03 (6.39-8.54) | 7.21 (5.94-9.92) | 0.98 |
| Perceptron | 4 | one example, ms | 0.083 (0.041-0.086) | 0.070 (0.045-0.095) | 1.19 |
| Perceptron | 4 | peak memory, MB | 66.7 (66.6-66.9) | 787 (787-787) | 0.08 |
| Perceptron | 1 | step, ms | 4.59 (4.06-7.30) | 7.05 (6.42-8.96) | 0.65 |
| Perceptron | 1 | batch inference, ms | 20.4 (14.8-22.2) | 21.1 (18.8-21.9) | 0.97 |
| Perceptron | 1 | one example, ms | 0.083 (0.047-0.086) | 0.105 (0.099-0.121) | 0.79 |
| Perceptron | 1 | peak memory, MB | 66.8 (66.4-67.0) | 784 (783-784) | 0.09 |
| Convolutional classifier | 4 | step, ms | 8.10 (7.76-8.54) | 13.0 (12.2-14.5) | 0.62 |
| Convolutional classifier | 4 | batch inference, ms | 51.6 (41.9-57.6) | 84.9 (72.3-99.3) | 0.61 |
| Convolutional classifier | 4 | one example, ms | 0.076 (0.065-0.089) | 0.306 (0.258-0.352) | 0.25 |
| Convolutional classifier | 4 | peak memory, MB | 140 (140-140) | 788 (788-792) | 0.18 |
| Convolutional classifier | 1 | step, ms | 12.5 (10.9-13.8) | 27.1 (23.2-27.9) | 0.46 |
| Convolutional classifier | 1 | batch inference, ms | 102 (91.4-107) | 223 (208-246) | 0.46 |
| Convolutional classifier | 1 | one example, ms | 0.070 (0.047-0.089) | 0.369 (0.282-0.429) | 0.19 |
| Convolutional classifier | 1 | peak memory, MB | 103 (103-103) | 788 (787-790) | 0.13 |
| Small transformer | 4 | step, ms | 15.1 (12.6-15.8) | 34.1 (25.9-35.3) | 0.44 |
| Small transformer | 4 | batch inference, ms | 7.12 (5.97-8.21) | 9.82 (9.19-12.5) | 0.72 |
| Small transformer | 4 | one example, ms | 0.750 (0.717-0.844) | 2.09 (1.97-2.36) | 0.36 |
| Small transformer | 4 | peak memory, MB | 44.7 (44.7-44.8) | 793 (788-800) | 0.06 |
| Small transformer | 1 | step, ms | 32.1 (24.7-32.6) | 48.4 (41.6-61.1) | 0.66 |
| Small transformer | 1 | batch inference, ms | 21.9 (14.2-24.1) | 25.9 (20.1-33.6) | 0.85 |
| Small transformer | 1 | one example, ms | 0.797 (0.482-0.836) | 2.00 (1.32-2.25) | 0.40 |
| Small transformer | 1 | peak memory, MB | 44.6 (44.5-45.1) | 791 (787-796) | 0.06 |
| Image model | 4 | step, ms | 70.4 (57.0-79.2) | 84.2 (73.7-90.9) | 0.84 |
| Image model | 4 | peak memory, MB | 90.8 (89.4-92.6) | 822 (809-826) | 0.11 |
| Image model | 1 | step, ms | 153 (128-228) | 188 (125-226) | 0.81 |
| Image model | 1 | peak memory, MB | 76.9 (76.4-77.2) | 808 (806-830) | 0.10 |
| Sequence model | 4 | step, ms | 274 (267-324) | 374 (302-448) | 0.73 |
| Sequence model | 4 | peak memory, MB | 232 (232-232) | 927 (921-937) | 0.25 |
| Sequence model | 1 | step, ms | 645 (630-722) | 677 (537-868) | 0.95 |
| Sequence model | 1 | peak memory, MB | 232 (231-232) | 912 (906-919) | 0.25 |
| Decoder training | 4 | step, ms | 256 (241-274) | 265 (242-332) | 0.97 |
| Decoder training | 4 | peak memory, MB | 254 (254-255) | 935 (910-951) | 0.27 |
| Decoder training | 1 | step, ms | 713 (619-822) | 610 (529-747) | 1.17 |
| Decoder training | 1 | peak memory, MB | 254 (254-254) | 898 (898-931) | 0.28 |
| GRU training | 4 | step, ms | 73.4 (63.2-84.5) | 124 (91.4-160) | 0.59 |
| GRU training | 4 | peak memory, MB | 48.6 (48.1-48.7) | 810 (801-816) | 0.06 |
| GRU training | 1 | step, ms | 83.0 (66.1-105) | 129 (88.8-144) | 0.64 |
| GRU training | 1 | peak memory, MB | 48.6 (48.3-48.7) | 812 (805-820) | 0.06 |
| Larger transformer | 4 | step, ms | 1163 (1033-1181) | 1094 (1069-1212) | 1.06 |
| Larger transformer | 4 | peak memory, MB | 802 (801-802) | 1543 (1507-1594) | 0.52 |
| Larger transformer | 1 | step, ms | 3026 (2594-3347) | 2696 (2679-3286) | 1.12 |
| Larger transformer | 1 | peak memory, MB | 802 (801-802) | 1545 (1518-1623) | 0.52 |

"Sequence model" is a training step; the evening table calls the same row
"Sequence inference" by mistake.

## Release build of `bench/ai/seq/seq_train.dovy`

| Measure | Value |
|---|---|
| Build time, `--release --cpu native`, empty cache, 3 builds | 73.2, 76.0, 76.9 s |
| Binary size | 6.2 MB (10.1 MB in the evening) |

## Evening binaries against these, same host, in turn, 4 threads

Three runs each, median. This is the comparison that shows what changed in Dovy.

| Measure | Evening | Night |
|---|---|---|
| Small transformer, step, ms | 14.6 | 13.3 |
| Small transformer, batch inference, ms | 9.92 | 6.69 |
| Small transformer, one example, ms | 0.942 | 0.764 |
| Larger transformer, step, ms | 1082 | 1022 |
| Decoder training, step, ms | 345 | 261 |
| GRU training, step, ms | 75.7 | 64.1 |

## A regression in this table: the convolutional classifier's batch inference

Built just before and at c3f7de58 (runtime: mappings from 1 MiB), same host,
in turn, five runs, median:

| Measure | Before | At c3f7de58 |
|---|---|---|
| Batch inference, 4 threads, ms | 24.7 | 44.8 |
| Batch inference, 1 thread, ms | 53.4 | 92.9 |
| Page faults of the whole run, 1 thread | 32 410 | 248 260 |

So the 0.61 and 0.46 above are not only the host: without it they would be
near 0.3.
