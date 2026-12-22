# AI suite on the CPU, 2026-12-22

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel(R) Xeon(R) Processor @ 2.10GHz). dovy 0.4.0; PyTorch 2.16.0+cu132, JAX 0.12.1 (Python 3.13.18). Median of 3 runs. Programs: `bench/ai/`.

## Multilayer perceptron

| Runtime | Step (ms) | Samples/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 2048 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 1.02 | 125156 | 1.43 | 60 | 0.022 | 3.36 | 0.58 | 0.0001 | 1.0000 |
| PyTorch, 1 thread | 2.85 | 44928 | 8.69 | 782 | 0.026 | 7.58 | 4.19 | 0.0001 | 1.0000 |
| PyTorch, 4 threads | 1.40 | 91422 | 6.33 | 785 | 0.026 | 3.15 | 3.87 | 0.0001 | 1.0000 |
| JAX, 4 threads | 2.04 | 62802 | 467.65 | 323 | 0.061 | 2.89 | 5.90 | 0.0001 | 1.0000 |

Dovy's program is one 10.2 MB executable.

## Convolutional classifier

| Runtime | Step (ms) | Images/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 1024 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 3.13 | 20455 | 4.73 | 156 | 0.035 | 11.54 | 0.88 | 0.0051 | 0.9990 |
| PyTorch, 1 thread | 9.06 | 7060 | 22.72 | 786 | 0.100 | 105.11 | 6.49 | 0.0063 | 0.9990 |
| PyTorch, 4 threads | 5.15 | 12435 | 15.50 | 787 | 0.088 | 42.89 | 5.08 | 0.0063 | 0.9990 |
| JAX, 4 threads | 9.62 | 6656 | 859.20 | 472 | 0.306 | 45.85 | 9.59 | 0.0092 | 1.0000 |

Dovy's program is one 10.2 MB executable.

## Transformer language model

| Runtime | Step (ms) | Tokens/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 32 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 7.31 | 140050 | 11.48 | 39 | 0.428 | 4.35 | 1.71 | 0.4400 | 0.8169 |
| PyTorch, 1 thread | 14.00 | 73151 | 22.82 | 788 | 0.509 | 9.27 | 6.48 | 0.3465 | 0.8730 |
| PyTorch, 4 threads | 10.77 | 95120 | 21.60 | 797 | 0.633 | 3.58 | 5.89 | 0.3465 | 0.8730 |
| JAX, 4 threads | 13.77 | 74380 | 1411.98 | 398 | 0.597 | 5.02 | 11.92 | 0.4295 | 0.8516 |

Dovy's program is one 10.7 MB executable.
