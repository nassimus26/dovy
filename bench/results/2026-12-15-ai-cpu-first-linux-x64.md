# AI suite on the CPU, 2026-12-15

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel(R) Xeon(R) Processor @ 2.10GHz). dovy 0.1.1; PyTorch 2.15.0+cu132 (Python 3.13.18). Median of 3 runs. Programs: `bench/ai/`.

## Multilayer perceptron

| Runtime | Step (ms) | Samples/s | First step (ms) | Peak memory (MB) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|
| Dovy | 12.85 | 9960 | 16.95 | 54 | 0.0007 | 1.0000 |
| PyTorch, 1 thread | 2.13 | 60138 | 19.33 | 739 | 0.0001 | 1.0000 |
| PyTorch, 4 threads | 1.28 | 99798 | 6.57 | 780 | 0.0001 | 1.0000 |

## Convolutional classifier

| Runtime | Step (ms) | Images/s | First step (ms) | Peak memory (MB) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|
| Dovy | 49.10 | 1304 | 54.78 | 203 | 0.0488 | 0.9844 |
| PyTorch, 1 thread | 7.76 | 8252 | 18.16 | 810 | 0.0063 | 0.9990 |
| PyTorch, 4 threads | 3.51 | 18212 | 13.10 | 811 | 0.0063 | 0.9990 |

## Transformer language model

| Runtime | Step (ms) | Tokens/s | First step (ms) | Peak memory (MB) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|
| Dovy | 185.30 | 5526 | 191.58 | 37 | 0.4726 | 0.8315 |
| PyTorch, 1 thread | 13.72 | 74634 | 41.91 | 752 | 0.3461 | 0.8730 |
| PyTorch, 4 threads | 8.44 | 121332 | 15.61 | 789 | 0.3462 | 0.8730 |
