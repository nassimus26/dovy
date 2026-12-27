# 14. Short versions

## Intro

Mathematics in Dovy: operators on your own types, exact and fast numbers, tensors, GPU code, and neural networks, alone or with NumPy and PyTorch.

## 14.1

- Mathematical code should read like mathematics.
- The libraries you know, such as NumPy and PyTorch, work from Dovy.
- A plain loop over numbers is fast: no need to rewrite it as library calls.

## 14.2

`a + b * c` works on your own types, such as matrices, money or vectors, when they implement the matching trait. The operators and their precedence are fixed, so nobody can invent new ones.

## 14.4

| Type | For |
|---|---|
| `Int`, `f64` and the other sizes | Everyday numbers |
| `Decimal` | Money: exact decimals |
| `BigInt` | Integers without a limit |
| `Rational` | Exact fractions |
| `f16`, `bf16` | Training models with less memory |

## 14.5

{example}

A release build turns this loop into vector instructions. You do not have to do it by hand.

## 14.6

{example}

- `+`, `@`, slices and comparisons on a Python object call Python's own.
- The data is shared, not copied, whenever possible.
- A Python exception becomes an `Err`, so `?` works.
- When a package describes its types, the editor completes its functions.

## 14.7

A `Tensor<T>` is an array with any number of dimensions. It behaves like a value, and shares its memory until one copy changes.

{example}

Several operations in a row become one loop, with no temporary array. On a GPU, use `DeviceTensor`: its type shows where the data is.

## 14.8

With the sizes in the type, multiplying two matrices that do not fit would be a compile error. This is still research: today, sizes are checked when the operation runs.

{example}

## 14.9

- **`@Kernel`** compiles a Dovy function for the GPU: CUDA, ROCm, Metal, Vulkan or WebGPU.
- **`@Differentiable`** makes the compiler write the derivative of a function, to train a model.

See [27.7 and 27.8](27-performance.md).

## 14.10

The `ml` package has the layers, losses and optimizers of PyTorch, under the same names, so a model can be moved layer by layer and its saved weights loaded.

- **Layers:** `Linear`, convolutions, normalization, pooling, `Embedding`, attention, transformers, `RNN`, `GRU`, `LSTM`.
- **Training:** the usual losses, `SGD`, `Adam`, `AdamW` and others, with schedules for the learning rate.
- **Smaller models:** quantization to 8 and 4 bits, and pruning.
