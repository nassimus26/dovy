# Dovy against PyTorch, end to end, 22 December (one slow host)

Main at 30cb5dd5, 4 cores, the same slow host for both sides (the evening's small
transformer takes 13 to 16 ms a step here for 5.9 on 22 December in the
evening): read the ratios, not the times. `dovy build --release --cpu
native`; PyTorch with MKL. Nine rounds, the cases in shuffled order, the two
sides of a case one after the other in shuffled order; `DOVY_THREADS` =
`AI_THREADS`. The ratio is Dovy's time over PyTorch's in the same round,
median of the rounds: below 1, Dovy is faster.

| Benchmark | Threads | Measure | Dovy, ms: best, median | PyTorch, ms: best, median | Ratio (median of the rounds) | Rounds Dovy won |
|---|---|---|---|---|---|---|
| Perceptron | 4 | step | 1.30, 1.48 | 2.64, 3.71 | 0.41 | 9 of 9 |
| Perceptron | 4 | batch inference | 5.27, 5.74 | 5.79, 7.02 | 0.81 | 8 of 9 |
| Perceptron | 4 | one example | 0.041, 0.065 | 0.045, 0.071 | 0.87 | 7 of 9 |
| Perceptron | 1 | step | 2.20, 3.08 | 3.91, 4.81 | 0.56 | 9 of 9 |
| Perceptron | 1 | batch inference | 11.5, 17.7 | 12.1, 19.1 | 0.95 | 6 of 9 |
| Perceptron | 1 | one example | 0.036, 0.061 | 0.064, 0.072 | 0.57 | 8 of 9 |
| Convolutional classifier | 4 | step | 5.44, 6.85 | 8.22, 11.1 | 0.66 | 9 of 9 |
| Convolutional classifier | 4 | batch inference | 16.3, 21.1 | 70.2, 76.5 | 0.26 | 9 of 9 |
| Convolutional classifier | 4 | one example | 0.048, 0.049 | 0.215, 0.266 | 0.22 | 9 of 9 |
| Convolutional classifier | 1 | step | 7.62, 8.46 | 13.3, 18.6 | 0.44 | 9 of 9 |
| Convolutional classifier | 1 | batch inference | 32.7, 38.3 | 172, 201 | 0.20 | 9 of 9 |
| Convolutional classifier | 1 | one example | 0.048, 0.049 | 0.206, 0.337 | 0.17 | 9 of 9 |
| Small transformer | 4 | step | 10.1, 11.9 | 22.6, 25.6 | 0.45 | 9 of 9 |
| Small transformer | 4 | batch inference | 5.39, 6.34 | 6.17, 8.05 | 0.82 | 9 of 9 |
| Small transformer | 4 | one example | 0.513, 0.608 | 1.24, 1.37 | 0.44 | 9 of 9 |
| Small transformer | 1 | step | 19.8, 25.9 | 32.9, 39.6 | 0.58 | 9 of 9 |
| Small transformer | 1 | batch inference | 13.4, 16.1 | 17.3, 21.4 | 0.76 | 6 of 9 |
| Small transformer | 1 | one example | 0.504, 0.806 | 1.18, 1.36 | 0.46 | 9 of 9 |
| Image model | 4 | step | 59.6, 64.2 | 63.2, 77.8 | 0.82 | 8 of 9 |
| Image model | 1 | step | 118, 150 | 136, 186 | 0.87 | 9 of 9 |
| Sequence model | 4 | step | 166, 225 | 278, 387 | 0.59 | 9 of 9 |
| Sequence model | 1 | step | 368, 525 | 447, 600 | 0.85 | 7 of 9 |
| Decoder | 4 | step | 202, 219 | 239, 273 | 0.77 | 9 of 9 |
| Decoder | 1 | step | 425, 595 | 532, 636 | 0.86 | 6 of 9 |
| GRU | 4 | step | 31.5, 35.2 | 87.6, 122 | 0.31 | 9 of 9 |
| GRU | 1 | step | 39.9, 54.7 | 87.7, 121 | 0.45 | 9 of 9 |
| Larger transformer | 4 | step | 886, 959 | 876, 979 | 0.97 | 6 of 9 |
| Larger transformer | 1 | step | 2018, 2756 | 2215, 2671 | 1.07 | 4 of 9 |

| Benchmark | Threads | Dovy, MB | Dovy, DOVY_KEEP_PERCENT=100, MB | PyTorch, MB | Step with 100 / without |
|---|---|---|---|---|---|
| Perceptron | 4 | 82 | 61 | 787 | 1.26 |
| Perceptron | 1 | 82 | 61 | 784 | 1.07 |
| Convolutional classifier | 4 | 157 | 127 | 790 | 1.04 |
| Convolutional classifier | 1 | 120 | 96 | 788 | 1.06 |
| Small transformer | 4 | 52 | 46 | 798 | 0.98 |
| Small transformer | 1 | 50 | 46 | 789 | 0.94 |
| Image model | 4 | 95 | 93 | 812 | 1.02 |
| Image model | 1 | 77 | 70 | 812 | 1.07 |
| Sequence model | 4 | 236 | 230 | 932 | 1.07 |
| Sequence model | 1 | 235 | 230 | 911 | 1.05 |
| Decoder | 4 | 246 | 234 | 910 | 1.18 |
| Decoder | 1 | 247 | 235 | 901 | 1.07 |
| GRU | 4 | 55 | 55 | 810 | 1.10 |
| GRU | 1 | 55 | 55 | 807 | 1.24 |
| Larger transformer | 4 | 802 | 796 | 1542 | 0.99 |
| Larger transformer | 1 | 805 | 797 | 1518 | 1.16 |

Memory: peak resident, median. The last column is from three rounds only and
within the noise for most rows.

`matmul/small_batch`: single products, best of four runs of each side, the
geometric mean of the ratios over the shapes.

| Products | Threads | Mean ratio | Shapes Dovy loses | Worst |
|---|---|---|---|---|
| a few rows @ w | 4 | 1.34 | 47 of 64 | 2.88: [1, 4096] @ [4096, 4096] |
| a few rows @ w.t | 4 | 1.66 | 51 of 64 | 8.8: [11, 4096] @ [4096, 64] |
| a.t @ b, few steps | 4 | 0.39 | 12 of 30 | 2.55: [1024, 1] @ [1, 1024] |
| a @ b, few steps | 4 | 0.38 | 12 of 30 | 2.54: [1024, 1] @ [1, 1024] |
| a few rows @ w | 1 | 1.05 | 32 of 64 | 2.55: [8, 512] @ [512, 4096] |
| a few rows @ w.t | 1 | 1.36 | 47 of 64 | 3.9: [12, 1024] @ [1024, 16] |
| a.t @ b, few steps | 1 | 0.43 | 7 of 30 | 1.15: [256, 16] @ [16, 256] |
| a @ b, few steps | 1 | 0.43 | 6 of 30 | 1.32: [256, 16] @ [16, 256] |

The only end-to-end row Dovy does not win is the larger transformer on one
thread (1.07, 4 rounds of 9, the better best time): even, within the noise. Its
five longest operations:

```text
operation             shape                               calls   total ms    ms/call   share   parts  GMAC/s
a.t @ b               512x2048 by 2048                       24    1340.09    55.8371    8.5%    1.0    38.4
a.t @ b               512x2048 by 512                        96    1278.68    13.3196    8.1%    1.0    40.3
a @ b.t               2048x2048 by 512                       24    1186.56    49.4402    7.6%    1.0    43.4
a @ b.t               2048x512 by 2048                       24    1183.54    49.3142    7.5%    1.0    43.5
a @ b.t               2048x512 by 512                        96    1180.53    12.2971    7.5%    1.0    43.6
```
