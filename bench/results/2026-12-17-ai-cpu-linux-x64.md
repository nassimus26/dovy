# AI suite on the CPU, 2026-12-17

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel(R) Xeon(R) Processor @ 2.10GHz). dovy 0.2.0; PyTorch 2.16.0+cu132, JAX 0.12.1 (Python 3.13.18). Median of 3 runs. Programs: `bench/ai/`.

## Multilayer perceptron

| Runtime | Step (ms) | Samples/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 2048 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 3.40 | 37628 | 5.02 | 61 | 0.042 | 11.70 | 1.25 | 0.0007 | 1.0000 |
| PyTorch, 1 thread | 2.75 | 46597 | 7.89 | 781 | 0.028 | 9.31 | 3.66 | 0.0001 | 1.0000 |
| PyTorch, 4 threads | 1.66 | 76933 | 7.47 | 785 | 0.028 | 3.16 | 3.33 | 0.0001 | 1.0000 |
| JAX, 4 threads | 2.47 | 51771 | 401.84 | 319 | 0.061 | 2.92 | 4.94 | 0.0001 | 1.0000 |

Dovy's program is one 6.9 MB executable.

## Convolutional classifier

| Runtime | Step (ms) | Images/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 1024 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 14.46 | 4427 | 22.75 | 399 | 0.105 | 174.07 | 5.81 | 0.0488 | 0.9844 |
| PyTorch, 1 thread | 9.54 | 6712 | 46.44 | 769 | 0.099 | 105.03 | 7.15 | 0.0063 | 0.9990 |
| PyTorch, 4 threads | 5.44 | 11755 | 15.61 | 785 | 0.092 | 34.93 | 4.40 | 0.0063 | 0.9990 |
| JAX, 4 threads | 9.76 | 6558 | 723.80 | 471 | 0.323 | 38.68 | 7.87 | 0.0092 | 1.0000 |

Dovy's program is one 6.9 MB executable.

## Transformer language model

| Runtime | Step (ms) | Tokens/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 32 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 36.02 | 28430 | 44.19 | 43 | 1.075 | 25.92 | 8.15 | 0.4726 | 0.8315 |
| PyTorch, 1 thread | 18.16 | 56374 | 56.59 | 752 | 0.615 | 9.86 | 7.51 | 0.3465 | 0.8730 |
| PyTorch, 4 threads | 10.45 | 98036 | 25.49 | 798 | 0.548 | 3.57 | 5.21 | 0.3465 | 0.8730 |
| JAX, 4 threads | 14.75 | 69415 | 1238.17 | 400 | 0.719 | 5.69 | 10.81 | 0.4295 | 0.8516 |

Dovy's program is one 7.0 MB executable.
