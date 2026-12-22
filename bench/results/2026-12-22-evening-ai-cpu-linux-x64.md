# AI suite on the CPU, 2026-12-22

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel(R) Xeon(R) Processor @ 2.10GHz). dovy 0.4.0; PyTorch 2.16.0+cu132, JAX 0.12.1 (Python 3.13.18). Median of 3 runs. Programs: `bench/ai/`.

## Multilayer perceptron

| Runtime | Step (ms) | Samples/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 2048 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 0.89 | 143247 | 1.37 | 60 | 0.023 | 2.76 | 0.55 | 0.0001 | 1.0000 |
| PyTorch, 1 thread | 2.10 | 60870 | 6.18 | 782 | 0.027 | 7.63 | 3.50 | 0.0001 | 1.0000 |
| PyTorch, 4 threads | 1.34 | 95764 | 7.04 | 785 | 0.025 | 2.73 | 3.24 | 0.0001 | 1.0000 |
| JAX, 4 threads | 1.92 | 66753 | 391.95 | 324 | 0.056 | 2.35 | 4.87 | 0.0001 | 1.0000 |

Dovy's program is one 11.3 MB executable.

## Convolutional classifier

| Runtime | Step (ms) | Images/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 1024 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 2.20 | 29059 | 3.93 | 157 | 0.024 | 7.47 | 0.64 | 0.0051 | 0.9990 |
| PyTorch, 1 thread | 9.33 | 6859 | 18.21 | 786 | 0.106 | 112.33 | 6.51 | 0.0063 | 0.9990 |
| PyTorch, 4 threads | 3.71 | 17271 | 15.92 | 788 | 0.083 | 35.81 | 4.44 | 0.0063 | 0.9990 |
| JAX, 4 threads | 8.98 | 7129 | 772.41 | 471 | 0.269 | 38.36 | 7.83 | 0.0092 | 1.0000 |

Dovy's program is one 11.4 MB executable.

## Transformer language model

| Runtime | Step (ms) | Tokens/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 32 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 5.14 | 199323 | 9.86 | 40 | 0.318 | 3.63 | 1.24 | 0.4400 | 0.8169 |
| PyTorch, 1 thread | 13.92 | 73545 | 23.45 | 796 | 0.497 | 7.23 | 5.92 | 0.3465 | 0.8730 |
| PyTorch, 4 threads | 8.72 | 117449 | 17.44 | 789 | 0.437 | 2.89 | 4.76 | 0.3465 | 0.8730 |
| JAX, 4 threads | 13.66 | 74968 | 1452.46 | 410 | 0.625 | 5.70 | 11.34 | 0.4295 | 0.8516 |

Dovy's program is one 11.8 MB executable.
