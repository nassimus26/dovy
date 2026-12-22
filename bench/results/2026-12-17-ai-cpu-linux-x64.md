# AI suite on the CPU, 2026-12-17

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel(R) Xeon(R) Processor @ 2.10GHz). dovy 0.2.0; PyTorch 2.16.0+cu132, JAX 0.12.1 (Python 3.13.18). Median of 3 runs. Programs: `bench/ai/`.

## Multilayer perceptron

| Runtime | Step (ms) | Samples/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 2048 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 2.52 | 50867 | 3.86 | 61 | 0.041 | 7.58 | 0.94 | 0.0007 | 1.0000 |
| PyTorch, 1 thread | 2.75 | 46627 | 7.57 | 781 | 0.026 | 9.06 | 3.47 | 0.0001 | 1.0000 |
| PyTorch, 4 threads | 1.76 | 72788 | 6.85 | 785 | 0.028 | 3.46 | 3.10 | 0.0001 | 1.0000 |
| JAX, 4 threads | 2.12 | 60285 | 323.29 | 319 | 0.058 | 2.78 | 4.35 | 0.0001 | 1.0000 |

Dovy's program is one 7.0 MB executable.

## Convolutional classifier

| Runtime | Step (ms) | Images/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 1024 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 12.16 | 5265 | 17.71 | 381 | 0.081 | 156.14 | 5.11 | 0.0488 | 0.9844 |
| PyTorch, 1 thread | 8.65 | 7402 | 21.72 | 786 | 0.098 | 101.51 | 5.95 | 0.0063 | 0.9990 |
| PyTorch, 4 threads | 5.05 | 12682 | 13.79 | 787 | 0.089 | 34.19 | 3.98 | 0.0063 | 0.9990 |
| JAX, 4 threads | 7.99 | 8015 | 581.56 | 463 | 0.185 | 33.63 | 6.84 | 0.0092 | 1.0000 |

Dovy's program is one 7.0 MB executable.

## Transformer language model

| Runtime | Step (ms) | Tokens/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 32 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 27.14 | 37734 | 34.10 | 43 | 1.097 | 18.47 | 6.08 | 0.4726 | 0.8315 |
| PyTorch, 1 thread | 17.50 | 58526 | 48.70 | 759 | 0.546 | 8.69 | 7.18 | 0.3465 | 0.8730 |
| PyTorch, 4 threads | 9.93 | 103107 | 23.86 | 795 | 0.521 | 3.45 | 4.82 | 0.3465 | 0.8730 |
| JAX, 4 threads | 13.53 | 75665 | 1142.82 | 396 | 0.587 | 5.30 | 9.84 | 0.4295 | 0.8516 |

Dovy's program is one 7.0 MB executable.
