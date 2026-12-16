# Dovy-AI documentation

The documentation of Dovy-AI, Dovy's own deep-learning stack, step 5.4 of the [roadmap](../../spec/roadmap.md). The same pages are on the website at [dovy.cc/dovy-ai](https://dovy.cc/dovy-ai/index.html).

Dovy-AI is about 43% done. Training on the CPU works today and is tested: tensors with packed matrix products on every core, compiled automatic differentiation, the `ml` package's layers, losses and optimizers, mixed precision, data loading on fibers, data-parallel training over cores and machines, and classical machine learning with the `learn` package. The benchmark against PyTorch is published for the CPU. GPU kernels and MLIR fusion are planned. Every page marks what is planned.

| Part | Covers | Status |
|---|---|---|
| [Overview](overview.md) | What Dovy-AI is and is not | Written |
| [Getting started](getting-started.md) | A first network trained in Dovy | Written |
| [Tensors](tensors.md) | `Tensor<T>`, views, broadcasting, `.npy` files | Written |
| [Automatic differentiation](automatic-differentiation.md) | `@Differentiable`, `grad`, `vjp`, `jvp`, `jacobian` | Written |
| [Layers and models](layers-and-models.md) | The `ml` package's layers, losses, optimizers, checkpoints | Written |
| [Training](training.md) | Batches on fibers, schedules, clipping, mixed precision | Written |
| [Memory](memory.md) | What the backward pass keeps, `@Checkpoint`, `@MemoryBudget` | Written |
| [Parallel and distributed](parallel-and-distributed.md) | Over cores and over a cluster's machines | Written |
| [Classical machine learning](classical-machine-learning.md) | The `learn` package for scikit-learn users | Written |
| [From PyTorch and Python](from-pytorch-and-python.md) | PyTorch checkpoints, the mapping, migration, Python libraries | Written |
| [GPU](gpu.md) | `@Kernel`, CUDA and Metal | Written (planned feature) |
| [API reference](api-reference.md) | `tensor`, `math.diff`, `ml` | Written |
| [Status](status.md) | What is done and what is left | Written |

## Licence

This documentation is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like Dovy's specification and documentation: anyone may read, share, translate and adapt it for non-commercial use, with attribution and under the same licence, and commercial use (a paid book, course or training built on it) needs a commercial licence ([COMMERCIAL-LICENSE.md](../../COMMERCIAL-LICENSE.md)). Dovy-AI's code, in the standard library's `tensor`, `ml` and `math.diff` packages, is licensed like the compiler, under the MIT License or the Apache License 2.0.
