# Layers and models

The `ml` package gives the building blocks of a model, on the CPU today: layers with their backward passes, losses, optimizers, schedules and checkpoints. Layers keep PyTorch's weight layouts and parameter names, so a model and its checkpoints move between the two.

## Layers

| Layer | Input shape | Notes |
|---|---|---|
| `Linear(inputs, outputs, seed)` | `[..., inputs]` | Weight `[outputs, inputs]` as in PyTorch, He initialisation |
| `Conv2d(channels, filters, kernel, stride, padding, seed)` | `[batch, channels, height, width]` | im2col onto the matrix product |
| `BatchNorm2d(channels)` | `[batch, channels, h, w]` | Running statistics kept as buffers |
| `MaxPool2d`, `AvgPool2d`, `GlobalAvgPool`, `Flatten` | `[batch, channels, h, w]` | |
| `LayerNorm(size)` | `[..., size]` | |
| `Embedding(count, size, seed)` | indices | |
| `PositionalEmbedding(positions, size, seed)` | `[batch, positions, size]` | |
| `MultiHeadAttention(size, heads, causal, seed)` | `[batch, positions, size]` | Batch first, separate query, key and value projections; causal by default |
| `Dropout(rate, seed)` | any | Off after `train(false)` |
| `ReLU`, `Tanh`, `GELU`, `Sigmoid` | any | |
| `Residual(layer)` | any | Adds its input to the layer's output |
| `Sequential([...])` | | Chains layers |

Every layer implements the `Layer` trait: `forward`, `backward`, `named` (its parameters under PyTorch's names), `buffers`, `parameters` and `train(on)`; layers with matrix products also take `autocast(precision)`.

## Losses

`mse`, `crossEntropy` (on logits, with class indices) and `binaryCrossEntropy` (from logits, stable for large ones) return a `Loss` with its `value` and `grad`, the gradient of the prediction, which `model.backward(loss.grad)` sends back through the model. The `@Differentiable` forms are `mseLoss` and `crossEntropyLoss` ([Automatic differentiation](automatic-differentiation.md)).

## Optimizers

| Optimizer | Notes |
|---|---|
| `SGD(parameters, rate, momentum)` | |
| `Adam(parameters, rate)` | `weightDecay` gives AdamW |
| `clipGradients(parameters, maxNorm)` | Clips by global norm |
| `cosineRate(step, steps, peak, warmup, floor)` | Cosine schedule with warm-up; assign it to the optimizer's `rate` each step |

`step()` updates the parameters in place and clears their gradients.

## Checkpoints

`save(model, path)` and `load(model, path)` write and read safetensors files under PyTorch's parameter names (`0.weight`, `2.bias`, running statistics of `BatchNorm2d` included). `loadTensors` reads `F32`, `F16`, `BF16` and `F64` tensors as `f32`, and `saveTensors` writes a list of named tensors. `loadTorch(model, path)` reads a checkpoint saved by PyTorch, mapping names that do not line up one to one; see [From PyTorch and Python](from-pytorch-and-python.md).

## Multi-task models

`gradients` and `projectConflicts` give per-task gradients over shared layers and PCGrad surgery, for models trained on several tasks at once, as genta is.

## An example

The program of [Getting started](getting-started.md) trains two models with these parts.



---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
