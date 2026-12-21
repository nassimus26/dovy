# Memory

A training step's peak memory decides the largest batch and model that fit. Dovy-AI's compiled backward pass keeps less than a tape-based framework does, and lets the compiler trade recomputation for memory under a budget. All of what follows works today.

## What the backward pass keeps

The pullback the compiler writes keeps only the forward values its derivatives read, and only the shapes of the others, so the rest of the forward pass's memory is freed as soon as it ends. Adjoints start at their first contribution and are summed in place (`accumulate`), and `relu`, `tanh` and `sqrt` are gone back through in one fused pass each (`dy.reluBackward(x)` and its siblings), so far fewer temporary tensors are made. The same holds for each iteration of a loop (a stack of layers written as `for`), and the gradient of a `List<Tensor>` parameter stores nothing for a tensor until its first gradient arrives.

## Gradients you do not need

`grad(f, wrt = (0, 1))`, and `valueAndGrad`, `vjp` and `valueAndStep` with `wrt`, compute the gradients of those parameters only: inputs and frozen weights cost no time and no memory in the backward pass.

## The optimizer inside the backward pass

```kotlin dovy
let step = valueAndStep(loss, adam, wrt = (0, 1))
let value = step(w.value, b.value, x, y)
```

`valueAndStep` runs a whole training step and hands each weight's gradient to the optimizer (`ml.SGD` or `ml.Adam`) as soon as the backward pass has finished it, so the gradients of the whole model are never held at once. Optimizers update weights in place: `w.scaledAdd(1.0, grad, -rate)` writes into `w`'s own memory when nothing else holds it, and copies first when something does.

## @Checkpoint

```kotlin dovy
@Differentiable
@Checkpoint
fun block(x: Tensor<f32>, w: Tensor<f32>): Tensor<f32> = gelu(linear(x, w))
```

A call to a `@Checkpoint` function keeps only its result; the backward pass runs it again to get its gradients. This trades compute for memory, as activation checkpointing does in other frameworks.

## @MemoryBudget

```kotlin dovy
@Differentiable
@MemoryBudget(bytes = 50_000_000)
fun model(x: Tensor<f32>, weights: List<Tensor<f32>>): f32 { ... }
```

With a budget, the compiler decides instead of you: it measures what each block a function calls keeps for the backward pass and how long each takes, keeps the blocks that would be the slowest to run again for each byte they hold, as many as fit the budget, and runs the rest again in the backward pass. `@Checkpoint` and `@MemoryBudget` work on blocks called in loops and branches too, such as the layers of a model applied one after the other.

## Planned

> **Planned.** One storage plan per training step with no allocation at all, and fused backward kernels on the GPU. The target of the specification (chapter 27) is a peak memory of at most 70% of the leading eager frameworks on the reference models without checkpointing, and a largest batch at least 1.4 times theirs.


---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
