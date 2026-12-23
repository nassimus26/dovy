# AI suite on the CPU, 2026-12-23

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel(R) Xeon(R) Processor @ 2.10GHz). dovy 0.4.0; PyTorch 2.16.0+cu132, JAX 0.12.1 (Python 3.13.18). Median of 5 runs. Programs: `bench/ai/`.

## Multilayer perceptron

| Runtime | Step (ms) | Samples/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 2048 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 0.95 | 135250 | 1.70 | 82 | 0.016 | 3.35 | 0.53 | 0.0001 | 1.0000 |
| PyTorch, 1 thread | 2.74 | 46689 | 7.71 | 784 | 0.027 | 9.24 | 3.90 | 0.0001 | 1.0000 |
| PyTorch, 4 threads | 1.91 | 66994 | 7.29 | 787 | 0.034 | 3.96 | 3.55 | 0.0001 | 1.0000 |
| JAX, 4 threads | 2.55 | 50118 | 408.28 | 320 | 0.066 | 2.98 | 4.68 | 0.0001 | 1.0000 |

Dovy's program is one 8.0 MB executable.

## Convolutional classifier

| Runtime | Step (ms) | Images/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 1024 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 2.45 | 26092 | 5.26 | 157 | 0.024 | 8.99 | 0.67 | 0.0051 | 0.9990 |
| PyTorch, 1 thread | 9.75 | 6562 | 19.13 | 788 | 0.104 | 106.53 | 6.46 | 0.0063 | 0.9990 |
| PyTorch, 4 threads | 5.04 | 12702 | 15.18 | 788 | 0.090 | 37.22 | 4.33 | 0.0063 | 0.9990 |
| JAX, 4 threads | 9.42 | 6793 | 629.18 | 473 | 0.445 | 40.21 | 7.54 | 0.0092 | 1.0000 |

Dovy's program is one 8.2 MB executable.

## Transformer language model

| Runtime | Step (ms) | Tokens/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 32 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 5.88 | 174093 | 9.98 | 52 | 0.330 | 3.17 | 1.34 | 0.4417 | 0.8179 |
| PyTorch, 1 thread | 18.52 | 55292 | 30.16 | 796 | 0.606 | 9.38 | 7.17 | 0.3465 | 0.8730 |
| PyTorch, 4 threads | 11.78 | 86902 | 22.07 | 798 | 0.564 | 3.73 | 5.61 | 0.3465 | 0.8730 |
| JAX, 4 threads | 17.94 | 57075 | 1281.14 | 404 | 0.848 | 6.86 | 11.45 | 0.4295 | 0.8516 |

Dovy's program is one 8.5 MB executable.
