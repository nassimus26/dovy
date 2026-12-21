# AI suite on the CPU, 2026-12-20

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel(R) Xeon(R) Processor @ 2.30GHz). dovy 0.4.0; PyTorch 2.16.0+cu132, JAX 0.12.1 (Python 3.13.18). Median of 3 runs. Programs: `bench/ai/`.

## Multilayer perceptron

| Runtime | Step (ms) | Samples/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 2048 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 2.82 | 45319 | 3.60 | 62 | 0.038 | 7.75 | 0.99 | 0.0001 | 1.0000 |
| PyTorch, 1 thread | 2.53 | 50640 | 8.53 | 782 | 0.030 | 11.05 | 4.07 | 0.0001 | 1.0000 |
| PyTorch, 4 threads | 1.27 | 101038 | 7.00 | 785 | 0.022 | 2.97 | 2.94 | 0.0001 | 1.0000 |
| JAX, 4 threads | 2.17 | 59021 | 341.29 | 321 | 0.072 | 2.94 | 4.90 | 0.0001 | 1.0000 |

Dovy's program is one 9.2 MB executable.

## Convolutional classifier

| Runtime | Step (ms) | Images/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 1024 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 12.01 | 5327 | 16.44 | 382 | 0.141 | 173.09 | 5.66 | 0.0051 | 0.9990 |
| PyTorch, 1 thread | 9.68 | 6609 | 19.04 | 786 | 0.114 | 98.18 | 6.24 | 0.0063 | 0.9990 |
| PyTorch, 4 threads | 5.42 | 11803 | 13.75 | 787 | 0.092 | 37.24 | 4.50 | 0.0063 | 0.9990 |
| JAX, 4 threads | 8.51 | 7522 | 537.08 | 459 | 0.269 | 41.79 | 6.78 | 0.0092 | 1.0000 |

Dovy's program is one 9.2 MB executable.

## Transformer language model

| Runtime | Step (ms) | Tokens/s | First step (ms) | Peak memory (MB) | Inference, one example (ms) | Inference, 32 examples (ms) | Whole run (s) | Last loss | Held-out accuracy |
|---|---|---|---|---|---|---|---|---|---|
| Dovy | 31.40 | 32616 | 35.58 | 44 | 1.329 | 20.29 | 6.97 | 0.4399 | 0.8193 |
| PyTorch, 1 thread | 21.28 | 48123 | 33.91 | 797 | 0.838 | 10.54 | 7.64 | 0.3465 | 0.8730 |
| PyTorch, 4 threads | 9.73 | 105199 | 18.03 | 789 | 0.669 | 4.09 | 5.61 | 0.3465 | 0.8730 |
| JAX, 4 threads | 16.13 | 63487 | 1025.86 | 397 | 0.700 | 6.30 | 10.11 | 0.4295 | 0.8516 |

Dovy's program is one 9.2 MB executable.

## What changed since 17 December

- **Same starting point.** The Dovy programs now start from PyTorch's default initialization (weights and biases uniform in ±1/sqrt(fan in), attention's input projections Glorot-uniform over the packed weight, normal embeddings) and the transformer uses exact GELU, PyTorch's default. The perceptron and the image classifier reach PyTorch's accuracy (1.000 and 0.999; the classifier had 0.984).
- **The transformer does the same arithmetic.** Loaded with PyTorch's own initial weights, Dovy's transformer gives PyTorch's losses to six digits for 20 steps and ends at PyTorch's 0.873 held-out accuracy and 0.347 loss. With weights drawn by each side's own generator, accuracy depends on the draw: over nine seeds PyTorch ends between 0.826 and 0.873 (mean 0.848), and Dovy over eight between 0.802 and 0.842 (mean 0.83). PyTorch's seed 1, used in these tables, is one of its best draws.
- **Exact GELU in vector lanes.** Exact GELU went through a scalar `erf` per element and took Dovy's transformer step from 24 to 43 ms; it now runs in `f32` lanes (`erf` within 1.5e-7) at the tanh form's cost.

## Where Dovy loses

Training steps on every core: PyTorch takes 0.31 to 0.45 times Dovy's step time, JAX 0.51 to 0.77 times. On one thread PyTorch takes 0.68 to 0.90 times. Inference on a whole batch takes 2.6 to 5 times PyTorch's time on every core. Using every core for small products is next (G21).
