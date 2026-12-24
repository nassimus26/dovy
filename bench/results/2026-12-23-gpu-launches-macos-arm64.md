# Small launches on an Apple GPU, 2026-12-23

Machine: Apple M5 Pro, 24 GB, macOS 26.7.2, other work running beside (load 8 to 11). dovy 0.5.0. Before: the library of 7acb5cff; after: this branch. The two programs took turns, three runs each of `bench/ai/gpu/launch.dovy` with `LAUNCHES=500`; the best of 15 rounds. Launches are queued one after the other, and the device waited for once a round.

Queue: the program's time to encode one. In all: the time of one with the GPU's work, over the round. Microseconds.

| Operation | Queue, before | Queue, after | In all, before | In all, after |
|---|---|---|---|---|
| add 16 x 64 | 1.69 | 1.49 | 2.00 | 1.84 |
| tanh 16 x 64 | 1.45 | 1.32 | 1.91 | 1.89 |
| add 2304 x 64 | 1.65 | 1.47 | 4.20 | 4.18 |
| tanh 2304 x 64 | 1.43 | 1.33 | 5.24 | 5.26 |
| add 2304 x 256 | 1.66 | 1.43 | 15.34 | 15.36 |
| tanh 2304 x 256 | 1.43 | 1.31 | 15.30 | 15.29 |
| product 32 x 64 x 64 | 2.10 | 1.87 | 42.80 | 4.87 |
| product 2304 x 64 x 64 | 13.65 | 1.86 | 14.82 | 6.94 |
| product 768 x 256 x 256 | 13.49 | 1.87 | 20.74 | 20.64 |
| product 2304 x 512 x 512 | 13.62 | 2.02 | 188.84 | 169.84 |
| product 2304 x 512 x 2048 | 13.86 | 2.06 | 655.00 | 638.64 |
| gradient of a weight of 64 x 64 over 2304 rows | 4.39 | 3.62 | 158.75 | 15.57 |
| layer of 64 x 64 over 2304 rows, both ways | 37.44 | 10.71 | 225.06 | 53.62 |
| gradient of a weight of 256 x 256 over 2304 rows | 13.45 | 13.49 | 62.42 | 62.46 |
| layer of 256 x 256 over 2304 rows, both ways | 50.54 | 25.42 | 309.46 | 186.20 |
| gradient of a weight of 512 x 512 over 2304 rows | 13.63 | 13.68 | 191.33 | 191.38 |
| layer of 512 x 512 over 2304 rows, both ways | 50.82 | 25.58 | 818.96 | 563.84 |

## Products, billion multiply-adds a second

| Shape | Before | After |
|---|---|---|
| 32 x 64 x 64 | 3 | 27 |
| 2304 x 64 x 64 | 637 | 1360 |
| 768 x 256 x 256 | 2427 | 2439 |
| 2304 x 512 x 512 | 3198 | 3556 |
| 2304 x 512 x 2048 | 3688 | 3783 |

A product launched and waited for alone costs 140 to 430 us at any of these sizes up to 2304 x 512 x 512, most of it the way of a command buffer to the GPU and back: a rate taken from one such product says little of the kernel. Elementwise operations of 2304 x 256 elements move at the speed of the memory; what they cost in all did not change.
