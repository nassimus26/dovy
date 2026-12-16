# AI suite on the CPU, 2026-12-16

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel(R) Xeon(R) Processor @ 2.10GHz). dovy 0.1.1; PyTorch 2.15.0+cu132 (Python 3.13.18). Median of 3 runs. Programs: `bench/ai/`.

## Multilayer perceptron

| Runtime | Step (ms) | Samples/s | First step (ms) | Peak memory (MB) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|
| Dovy | 6.31 | 20272 | 7.89 | 55 | 0.0007 | 1.0000 |
| PyTorch, 1 thread | 2.26 | 56662 | 7.39 | 780 | 0.0001 | 1.0000 |
| PyTorch, 4 threads | 1.37 | 93654 | 6.47 | 784 | 0.0001 | 1.0000 |

## Convolutional classifier

| Runtime | Step (ms) | Images/s | First step (ms) | Peak memory (MB) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|
| Dovy | 28.79 | 2223 | 36.18 | 254 | 0.0488 | 0.9844 |
| PyTorch, 1 thread | 8.91 | 7182 | 19.55 | 824 | 0.0063 | 0.9990 |
| PyTorch, 4 threads | 4.74 | 13497 | 13.29 | 825 | 0.0063 | 0.9990 |

## Transformer language model

| Runtime | Step (ms) | Tokens/s | First step (ms) | Peak memory (MB) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|
| Dovy | 80.40 | 12736 | 88.20 | 39 | 0.4726 | 0.8315 |
| PyTorch, 1 thread | 13.66 | 74967 | 23.26 | 789 | 0.3461 | 0.8730 |
| PyTorch, 4 threads | 8.22 | 124622 | 18.53 | 795 | 0.3462 | 0.8730 |
