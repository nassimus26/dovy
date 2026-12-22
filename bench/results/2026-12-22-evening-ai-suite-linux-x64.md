# AI suite against PyTorch, quiet machine, 22 December (evening)

Main at 04b9d93b (after the direct strided and transposed convolutions).
Each program built once with `dovy build --release --cpu native`; Dovy and
its PyTorch original run in turn five times per thread count
(`DOVY_THREADS` = `AI_THREADS` = 4, then 1; `seq_train` with
`BENCH_STEPS=20`). Median (range); peak resident memory from `os.wait4`.
Below 1 in the last column, Dovy is faster.

| Model | Threads | Measure | Dovy | PyTorch | Dovy / PyTorch |
|---|---|---|---|---|---|
| Perceptron | 4 | step, ms | 1.03 (0.85-1.07) | 1.49 (1.35-1.78) | 0.69 |
| Perceptron | 4 | batch inference, ms | 3.25 (2.60-3.57) | 3.23 (2.98-3.33) | 1.00 |
| Perceptron | 4 | one example, ms | 0.022 (0.021-0.043) | 0.027 (0.025-0.038) | 0.82 |
| Perceptron | 4 | peak memory, MB | 59.8 (59.6-60.0) | 786 (786-786) | 0.08 |
| Perceptron | 1 | step, ms | 2.15 (1.59-2.27) | 2.81 (2.10-2.87) | 0.76 |
| Perceptron | 1 | batch inference, ms | 8.07 (7.77-11.77) | 9.52 (7.43-11.60) | 0.85 |
| Perceptron | 1 | one example, ms | 0.023 (0.022-0.038) | 0.027 (0.026-0.043) | 0.84 |
| Perceptron | 1 | peak memory, MB | 59.6 (59.4-59.8) | 782 (782-783) | 0.08 |
| Convolutional classifier | 4 | step, ms | 2.70 (2.52-3.37) | 5.40 (3.87-5.95) | 0.50 |
| Convolutional classifier | 4 | batch inference, ms | 9.99 (9.83-10.67) | 43.2 (40.5-49.4) | 0.23 |
| Convolutional classifier | 4 | one example, ms | 0.024 (0.024-0.036) | 0.108 (0.087-0.110) | 0.22 |
| Convolutional classifier | 4 | peak memory, MB | 156 (156-158) | 787 (787-792) | 0.20 |
| Convolutional classifier | 1 | step, ms | 3.72 (3.38-5.51) | 9.38 (9.18-10.82) | 0.40 |
| Convolutional classifier | 1 | batch inference, ms | 22.6 (21.8-22.8) | 109 (104-117) | 0.21 |
| Convolutional classifier | 1 | one example, ms | 0.024 (0.024-0.038) | 0.107 (0.095-0.169) | 0.22 |
| Convolutional classifier | 1 | peak memory, MB | 126 (126-126) | 787 (787-787) | 0.16 |
| Small transformer | 4 | step, ms | 5.92 (5.45-6.40) | 8.85 (8.33-9.05) | 0.67 |
| Small transformer | 4 | batch inference, ms | 3.89 (3.56-4.72) | 3.58 (2.48-3.79) | 1.09 |
| Small transformer | 4 | one example, ms | 0.322 (0.307-0.465) | 0.461 (0.428-0.652) | 0.70 |
| Small transformer | 4 | peak memory, MB | 39.3 (39.2-39.8) | 788 (788-798) | 0.05 |
| Small transformer | 1 | step, ms | 10.2 (10.0-10.5) | 13.9 (13.3-14.4) | 0.74 |
| Small transformer | 1 | batch inference, ms | 8.51 (8.13-12.42) | 7.51 (7.06-8.43) | 1.13 |
| Small transformer | 1 | one example, ms | 0.301 (0.294-0.312) | 0.476 (0.447-0.488) | 0.63 |
| Small transformer | 1 | peak memory, MB | 40.0 (39.3-40.1) | 789 (786-796) | 0.05 |
| Image model | 4 | step, ms | 31.2 (23.7-33.5) | 31.5 (29.1-36.1) | 0.99 |
| Image model | 4 | peak memory, MB | 99.5 (97.3-102.1) | 809 (804-814) | 0.12 |
| Image model | 1 | step, ms | 74.0 (66.9-102.1) | 78.5 (73.8-85.4) | 0.94 |
| Image model | 1 | peak memory, MB | 74.3 (73.8-74.6) | 808 (805-816) | 0.09 |
| Sequence inference | 4 | step, ms | 146 (126-164) | 123 (111-142) | 1.19 |
| Sequence inference | 4 | peak memory, MB | 211 (211-211) | 929 (928-934) | 0.23 |
| Sequence inference | 1 | step, ms | 294 (287-314) | 276 (268-290) | 1.07 |
| Sequence inference | 1 | peak memory, MB | 208 (208-208) | 909 (900-924) | 0.23 |
| Decoder training | 4 | step, ms | 134 (126-147) | 96.4 (94.5-124.0) | 1.39 |
| Decoder training | 4 | peak memory, MB | 254 (254-254) | 918 (910-959) | 0.28 |
| Decoder training | 1 | step, ms | 345 (324-347) | 278 (270-311) | 1.24 |
| Decoder training | 1 | peak memory, MB | 251 (251-251) | 912 (898-932) | 0.28 |
| GRU training | 4 | step, ms | 28.8 (26.8-36.7) | 39.0 (35.4-57.8) | 0.74 |
| GRU training | 4 | peak memory, MB | 50.8 (50.5-51.1) | 808 (807-811) | 0.06 |
| GRU training | 1 | step, ms | 38.8 (36.9-39.8) | 42.2 (40.4-42.7) | 0.92 |
| GRU training | 1 | peak memory, MB | 50.8 (50.5-51.0) | 805 (804-820) | 0.06 |
| Larger transformer | 4 | step, ms | 532 (509-599) | 501 (435-523) | 1.06 |
| Larger transformer | 4 | peak memory, MB | 837 (837-838) | 1530 (1473-1571) | 0.55 |
| Larger transformer | 1 | step, ms | 1767 (1668-1906) | 1669 (1572-1715) | 1.06 |
| Larger transformer | 1 | peak memory, MB | 827 (827-828) | 1549 (1494-1553) | 0.53 |
