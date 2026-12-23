# Dovy against PyTorch, end to end, 23 December

Main at c63dccadb, 4 cores (Xeon at 2.1 GHz, 2 MB of second cache a core), a
shared cloud machine with nothing else of ours running: about twice as fast as
the host of the [22 December table](2026-12-22-end-to-end-ai-linux-x64.md), so
compare the ratios of the two, not the times. `dovy build --release --cpu
native`; PyTorch with MKL. Nine rounds, the cases in shuffled order, the two
sides of a case one after the other in shuffled order; `DOVY_THREADS` =
`AI_THREADS`. The ratio is Dovy's time over PyTorch's in the same round,
median of the rounds: below 1, Dovy is faster.

| Benchmark | Threads | Measure | Dovy, ms: best, median | PyTorch, ms: best, median | Ratio (median of the rounds) | Rounds Dovy won |
|---|---|---|---|---|---|---|
| Perceptron | 4 | step | 0.814, 0.892 | 1.62, 1.84 | 0.49 | 9 of 9 |
| Perceptron | 4 | batch inference | 2.65, 3.14 | 3.10, 3.90 | 0.83 | 9 of 9 |
| Perceptron | 4 | one example | 0.011, 0.016 | 0.026, 0.028 | 0.55 | 9 of 9 |
| Perceptron | 1 | step | 1.54, 1.78 | 2.57, 2.92 | 0.62 | 9 of 9 |
| Perceptron | 1 | batch inference | 7.08, 8.42 | 7.63, 9.49 | 0.89 | 7 of 9 |
| Perceptron | 1 | one example | 0.013, 0.017 | 0.022, 0.028 | 0.53 | 9 of 9 |
| Convolutional classifier | 4 | step | 2.36, 2.81 | 4.31, 5.14 | 0.50 | 9 of 9 |
| Convolutional classifier | 4 | batch inference | 8.57, 11.3 | 40.1, 46.4 | 0.23 | 9 of 9 |
| Convolutional classifier | 4 | one example | 0.018, 0.024 | 0.090, 0.108 | 0.24 | 9 of 9 |
| Convolutional classifier | 1 | step | 3.27, 4.08 | 8.23, 10.4 | 0.38 | 9 of 9 |
| Convolutional classifier | 1 | batch inference | 23.9, 26.4 | 108, 112 | 0.23 | 9 of 9 |
| Convolutional classifier | 1 | one example | 0.019, 0.024 | 0.102, 0.108 | 0.22 | 9 of 9 |
| Small transformer | 4 | step | 5.35, 6.55 | 10.6, 12.0 | 0.51 | 9 of 9 |
| Small transformer | 4 | batch inference | 2.85, 3.57 | 3.63, 4.11 | 0.81 | 9 of 9 |
| Small transformer | 4 | one example | 0.323, 0.348 | 0.551, 0.577 | 0.56 | 9 of 9 |
| Small transformer | 1 | step | 11.4, 12.9 | 18.2, 19.1 | 0.68 | 9 of 9 |
| Small transformer | 1 | batch inference | 8.06, 9.73 | 8.31, 9.52 | 0.95 | 6 of 9 |
| Small transformer | 1 | one example | 0.297, 0.314 | 0.478, 0.622 | 0.54 | 9 of 9 |
| Image model | 4 | step | 33.2, 35.8 | 35.2, 40.8 | 0.87 | 9 of 9 |
| Image model | 1 | step | 77.8, 82.5 | 95.5, 100 | 0.81 | 8 of 9 |
| Sequence model | 4 | step | 104, 117 | 149, 176 | 0.67 | 9 of 9 |
| Sequence model | 1 | step | 249, 275 | 335, 354 | 0.76 | 9 of 9 |
| Decoder | 4 | step | 100, 121 | 130, 153 | 0.76 | 9 of 9 |
| Decoder | 1 | step | 276, 326 | 330, 347 | 0.93 | 7 of 9 |
| GRU | 4 | step | 20.1, 20.6 | 42.1, 56.8 | 0.41 | 9 of 9 |
| GRU | 1 | step | 26.6, 28.5 | 45.7, 53.9 | 0.51 | 9 of 9 |
| Larger transformer | 4 | step | 565, 630 | 545, 640 | 0.97 | 5 of 9 |
| Larger transformer | 1 | step | 1628, 1880 | 1652, 1800 | 1.02 | 3 of 9 |

| Benchmark | Threads | Dovy, MB | Dovy, DOVY_KEEP_PERCENT=100, MB | PyTorch, MB | Step with 100 / without |
|---|---|---|---|---|---|
| Perceptron | 4 | 82 | 61 | 787 | 1.08 |
| Perceptron | 1 | 82 | 60 | 783 | 0.91 |
| Convolutional classifier | 4 | 157 | 127 | 790 | 1.10 |
| Convolutional classifier | 1 | 120 | 96 | 788 | 0.83 |
| Small transformer | 4 | 52 | 46 | 796 | 1.01 |
| Small transformer | 1 | 50 | 46 | 794 | 0.98 |
| Image model | 4 | 95 | 91 | 814 | 1.09 |
| Image model | 1 | 77 | 70 | 810 | 1.09 |
| Sequence model | 4 | 237 | 231 | 925 | 1.15 |
| Sequence model | 1 | 236 | 232 | 912 | 1.12 |
| Decoder | 4 | 246 | 234 | 920 | 1.20 |
| Decoder | 1 | 246 | 234 | 904 | 1.15 |
| GRU | 4 | 55 | 54 | 812 | 0.99 |
| GRU | 1 | 55 | 55 | 807 | 0.91 |
| Larger transformer | 4 | 802 | 796 | 1557 | 1.05 |
| Larger transformer | 1 | 806 | 797 | 1526 | 1.03 |

Memory: peak resident, median. The last column is from three rounds only and
within the noise for most rows.

`matmul/small_batch`: single products, best of four runs of each side, the
geometric mean of the ratios over the shapes, beside that of 22 December.

| Products | Threads | Mean ratio, 22 Dec | Mean ratio | Shapes Dovy loses | Worst |
|---|---|---|---|---|---|
| a few rows @ w | 4 | 1.34 | 1.10 | 35 of 64 | 2.88: [4, 64] @ [64, 4096] |
| a few rows @ w.t | 4 | 1.66 | 0.90 | 23 of 64 | 2.54: [1, 1024] @ [1024, 1024] |
| a.t @ b, few steps | 4 | 0.39 | 0.34 | 9 of 30 | 1.72: [256, 1] @ [1, 256] |
| a @ b, few steps | 4 | 0.38 | 0.34 | 10 of 30 | 2.07: [1024, 1] @ [1, 1024] |
| a few rows @ w | 1 | 1.05 | 1.13 | 38 of 64 | 2.66: [8, 1024] @ [1024, 16] |
| a few rows @ w.t | 1 | 1.36 | 0.85 | 23 of 64 | 2.09: [16, 64] @ [64, 4096] |
| a.t @ b, few steps | 1 | 0.43 | 0.48 | 10 of 30 | 1.48: [256, 4] @ [4, 256] |
| a @ b, few steps | 1 | 0.43 | 0.48 | 9 of 30 | 1.69: [256, 16] @ [16, 256] |

Dovy is ahead in 27 of the 28 end-to-end rows; the larger transformer on one
thread is even (1.02, 3 rounds of 9). Among single products, a few rows by a
weight read as it is (`@ w`) are the ones Dovy loses on average.
