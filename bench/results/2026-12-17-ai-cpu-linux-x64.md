# AI suite on the CPU, 2026-12-17

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel(R) Xeon(R) Processor @ 2.10GHz). dovy 0.2.0; PyTorch 2.16.0+cu132, JAX 0.12.1 (Python 3.13.18). Median of 3 runs. Programs: `bench/ai/`.

## Multilayer perceptron

| Runtime | Step (ms) | Samples/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 2048 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 4.98 | 25713 | 6.42 | 64 | 0.042 | 14.73 | 1.58 | 0.0007 | 1.0000 |
| PyTorch, 1 thread | 2.74 | 46748 | 8.20 | 1121 | 0.027 | 9.45 | 3.64 | 0.0001 | 1.0000 |
| PyTorch, 4 threads | 1.66 | 77167 | 8.73 | 1124 | 0.025 | 3.47 | 3.46 | 0.0001 | 1.0000 |
| JAX, 4 threads | 2.40 | 53358 | 388.76 | 366 | 0.074 | 3.16 | 4.78 | 0.0001 | 1.0000 |

Dovy's program is one 6.6 MB executable.

## Convolutional classifier

| Runtime | Step (ms) | Images/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 1024 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 16.74 | 3823 | 22.70 | 381 | 0.107 | 182.02 | 6.29 | 0.0488 | 0.9844 |
| PyTorch, 1 thread | 10.25 | 6242 | 19.45 | 1135 | 0.086 | 108.32 | 6.62 | 0.0063 | 0.9990 |
| PyTorch, 4 threads | 5.92 | 10811 | 13.87 | 1136 | 0.102 | 44.23 | 4.70 | 0.0063 | 0.9990 |
| JAX, 4 threads | 9.88 | 6479 | 670.42 | 507 | 0.288 | 42.79 | 7.83 | 0.0092 | 1.0000 |

Dovy's program is one 6.6 MB executable.

## Transformer language model

| Runtime | Step (ms) | Tokens/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 32 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 48.10 | 21288 | 56.88 | 41 | 1.400 | 35.02 | 10.86 | 0.4726 | 0.8315 |
| PyTorch, 1 thread | 18.74 | 54642 | 27.71 | 1141 | 0.653 | 9.97 | 7.15 | 0.3465 | 0.8730 |
| PyTorch, 4 threads | 12.07 | 84853 | 20.18 | 1143 | 0.746 | 4.29 | 5.75 | 0.3465 | 0.8730 |
| JAX, 4 threads | 16.79 | 60987 | 1354.93 | 440 | 0.749 | 6.91 | 11.83 | 0.4295 | 0.8516 |

Dovy's program is one 6.7 MB executable.
