# Overview

Dovy-AI is a deep-learning stack written in Dovy and compiled ahead of time. Tensors, kernels, automatic differentiation, layers and optimizers are Dovy code, so a model is an ordinary program: type-checked, optimized with the rest of the code, and shipped as one native binary with no Python runtime behind it. It is not a wrapper around PyTorch.

> **Status.** About 49% done (step 5.4 of the [roadmap](../../spec/roadmap.md)). Training on the CPU works and is tested; GPU kernels and MLIR fusion are next. See [Status](status.md).

## The parts

| Package | What it gives | Status |
|---|---|---|
| `tensor` | `Tensor<T>` of `f32`, `f64`, `f16`, `bf16` or `Int`: views, broadcasting, reductions, `softmax`, `@` on SIMD lanes, `.npy` files | Works on the CPU |
| `math.diff` | `@Differentiable` and the gradients the compiler writes: `grad`, `valueAndGrad`, `vjp`, `jvp`, `jacobian`, `valueAndStep` | Works |
| `ml` | Layers, losses, optimizers, schedules, clipping, mixed precision, data loading on fibers, safetensors checkpoints under PyTorch's names, data-parallel training | Works on the CPU |
| `ml.distributed` | Data-parallel training across a cluster's machines over remote tasks | Works |
| `ml.cluster` | `DataParallel`, the trainer for a cluster: all nodes at once, lost nodes' rows run again, joining nodes used, checkpoint and resume | Works |
| `gpu` | `@Kernel` for CUDA and Metal through MLIR; Dovy's own matrix-product, attention and normalization kernels | Planned |
| `learn` | Classical machine learning for scikit-learn users | Works |
| `python.*` | Typed bindings to NumPy, pandas, Polars, matplotlib, SciPy, ONNX, OpenCV and more | Most work today ([Data science libraries](../../docs/23-data-science-libraries.md)) |

## Why its own stack

- **One binary.** Training and serving need no Python interpreter, no CUDA toolkit installed by hand, no version matrix. The model, its data pipeline and the service around it are one program.
- **Gradients written by the compiler.** `@Differentiable` makes the compiler write a function's reverse-mode derivative as Dovy code at compile time, optimized like the rest. The backward pass keeps only what its derivatives read ([Memory](memory.md)).
- **Fibers for data.** Loading and decoding run on fibers beside training, with no worker processes and no pickling.
- **PyTorch's names.** Layers keep PyTorch's weight layouts and parameter names, so checkpoints load in both directions ([From PyTorch and Python](from-pytorch-and-python.md)).

## Competes with

PyTorch and JAX. The reference models (a multilayer perceptron, a convolutional image classifier and a small transformer language model) are migrated from their PyTorch originals and measured for step time, memory and the largest batch that fits, on CPU, CUDA and Metal; then genta, a real multi-task model, is rewritten on Dovy-AI ([the genta rewrite](../../docs/first-projects/02-genta-rewrite.md)). Results are published with the cases Dovy loses.


---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
