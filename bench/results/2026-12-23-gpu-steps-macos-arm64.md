# Training steps on an Apple GPU, 2026-12-23

Machine: Apple M5 Pro, 24 GB, macOS 26.7.2, other work running beside (load 5 to 6). dovy 0.5.0. Before: the library of 6b23c028; after: this branch. The two programs took turns, three runs each of `bench/ai/gpu/train.dovy` with `BENCH_STEPS=20 BENCH_RUNS=5` (lm-large: one run, 3 steps, 2 rounds); the median of the runs. Milliseconds a step.

PyTorch: 2.16.0 on MPS, the figures recorded on this machine earlier the same day (bench/PERF.md), not run again beside these.

| Model | Before | After | PyTorch, MPS |
|---|---|---|---|
| mlp | 0.223 | 0.162 | 0.479 |
| cnn | 3.546 | 0.531 | 0.544 |
| gru | 4.635 | 2.997 | 19.437 |
| lm | 9.574 | 0.950 | 1.854 |
| lm-large | 1553 | 89.700 | not measured |

The first run before met another program's load and is kept (0.684, 5.312 and 10.579 ms for the first three). The cnn is level with PyTorch, not ahead: 2 to 4% is less than two runs on different occasions can tell apart. Losses are the same before and after to seven digits, but for the mlp (1.18944 for 1.19089 after these steps), whose first products are now summed in parts; against sums in 64 bits, their error is smaller than the CPU's or, for the longest sums, up to 1.4 times it.

Without the matrix hardware of an M5's cores (`DOVY_METAL_TENSOR=0`, the route of older Apple GPUs, on this M5), one run:

| Model | After |
|---|---|
| mlp | 0.234 |
| cnn | 0.531 |
| gru | 4.395 |
| lm | 1.489 |
