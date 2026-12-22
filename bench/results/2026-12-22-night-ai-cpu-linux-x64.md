# AI suite on the CPU, 2026-12-22

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel(R) Xeon(R) Processor @ 2.80GHz). dovy 0.4.0; PyTorch 2.16.0+cu132, JAX 0.12.1 (Python 3.13.18). Median of 3 runs. Programs: `bench/ai/`.

## Multilayer perceptron

| Runtime | Step (ms) | Samples/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 2048 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 1.89 | 67771 | 3.76 | 67 | 0.080 | 6.48 | 1.07 | 0.0001 | 1.0000 |
| PyTorch, 1 thread | 6.25 | 20485 | 13.28 | 783 | 0.118 | 17.54 | 8.76 | 0.0001 | 1.0000 |
| PyTorch, 4 threads | 4.92 | 26041 | 17.22 | 787 | 0.079 | 9.33 | 8.29 | 0.0001 | 1.0000 |
| JAX, 4 threads | 4.37 | 29312 | 705.84 | 326 | 0.195 | 5.59 | 9.18 | 0.0001 | 1.0000 |

Dovy's program is one 7.1 MB executable.

## Convolutional classifier

| Runtime | Step (ms) | Images/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 1024 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 7.93 | 8072 | 10.52 | 140 | 0.082 | 41.73 | 2.12 | 0.0051 | 0.9990 |
| PyTorch, 1 thread | 20.43 | 3132 | 63.58 | 788 | 0.346 | 218.07 | 14.23 | 0.0063 | 0.9990 |
| PyTorch, 4 threads | 12.52 | 5114 | 34.87 | 790 | 0.266 | 74.18 | 8.99 | 0.0063 | 0.9990 |
| JAX, 4 threads | 16.64 | 3846 | 1086.03 | 467 | 0.647 | 69.46 | 13.60 | 0.0092 | 1.0000 |

Dovy's program is one 7.3 MB executable.

## Transformer language model

| Runtime | Step (ms) | Tokens/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 32 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 14.78 | 69269 | 24.46 | 45 | 0.638 | 5.99 | 3.30 | 0.4399 | 0.8184 |
| PyTorch, 1 thread | 43.41 | 23589 | 58.30 | 796 | 2.207 | 17.66 | 16.52 | 0.3465 | 0.8730 |
| PyTorch, 4 threads | 29.73 | 34441 | 44.30 | 798 | 1.750 | 10.99 | 12.48 | 0.3465 | 0.8730 |
| JAX, 4 threads | 31.08 | 32943 | 2813.81 | 397 | 1.382 | 11.38 | 22.31 | 0.4295 | 0.8516 |

Dovy's program is one 7.7 MB executable.
