# AI suite on the CPU, 2026-12-16

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel(R) Xeon(R) Processor @ 2.10GHz). dovy 0.1.1; PyTorch 2.15.0+cu132 (Python 3.13.18). Median of 3 runs. Programs: `bench/ai/`.

## Multilayer perceptron

| Runtime | Step (ms) | Samples/s | First step (ms) | Peak memory (MB) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|
| Dovy | 6.34 | 20198 | 7.92 | 55 | 0.0007 | 1.0000 |
| PyTorch, 1 thread | 2.14 | 59785 | 6.85 | 778 | 0.0001 | 1.0000 |
| PyTorch, 4 threads | 1.33 | 96252 | 5.75 | 782 | 0.0001 | 1.0000 |

## Convolutional classifier

| Runtime | Step (ms) | Images/s | First step (ms) | Peak memory (MB) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|
| Dovy | 41.02 | 1560 | 45.02 | 210 | 0.0488 | 0.9844 |
| PyTorch, 1 thread | 7.72 | 8291 | 17.13 | 812 | 0.0063 | 0.9990 |
| PyTorch, 4 threads | 3.81 | 16778 | 12.94 | 816 | 0.0063 | 0.9990 |

## Transformer language model

| Runtime | Step (ms) | Tokens/s | First step (ms) | Peak memory (MB) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|
| Dovy | 79.53 | 12876 | 86.78 | 39 | 0.4726 | 0.8315 |
| PyTorch, 1 thread | 14.27 | 71742 | 26.44 | 792 | 0.3461 | 0.8730 |
| PyTorch, 4 threads | 8.49 | 120569 | 20.79 | 793 | 0.3462 | 0.8730 |
