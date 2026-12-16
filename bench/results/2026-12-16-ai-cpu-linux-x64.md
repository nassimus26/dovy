# AI suite on the CPU, 2026-12-16

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel(R) Xeon(R) Processor @ 2.10GHz). dovy 0.1.1; PyTorch 2.15.0+cu132 (Python 3.13.18). Median of 3 runs. Programs: `bench/ai/`.

## Multilayer perceptron

| Runtime | Step (ms) | Samples/s | First step (ms) | Peak memory (MB) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|
| Dovy | 7.13 | 17960 | 12.26 | 56 | 0.0007 | 1.0000 |
| PyTorch, 1 thread | 2.45 | 52207 | 12.09 | 778 | 0.0001 | 1.0000 |
| PyTorch, 4 threads | 1.87 | 68412 | 8.37 | 782 | 0.0001 | 1.0000 |

## Convolutional classifier

| Runtime | Step (ms) | Images/s | First step (ms) | Peak memory (MB) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|
| Dovy | 32.57 | 1965 | 43.43 | 252 | 0.0488 | 0.9844 |
| PyTorch, 1 thread | 10.91 | 5864 | 23.17 | 823 | 0.0063 | 0.9990 |
| PyTorch, 4 threads | 4.84 | 13215 | 18.04 | 816 | 0.0063 | 0.9990 |

## Transformer language model

| Runtime | Step (ms) | Tokens/s | First step (ms) | Peak memory (MB) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|
| Dovy | 75.83 | 13504 | 87.34 | 40 | 0.4726 | 0.8315 |
| PyTorch, 1 thread | 17.86 | 57320 | 33.69 | 792 | 0.3461 | 0.8730 |
| PyTorch, 4 threads | 11.98 | 85484 | 26.29 | 792 | 0.3462 | 0.8730 |
