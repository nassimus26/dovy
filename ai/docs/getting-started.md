# Getting started

This page trains a first network with Dovy-AI. Nothing needs installing beyond the `dovy` tool: `tensor`, `ml` and `math.diff` are part of the standard library, compiled into a program by its imports.

## Create a project

```sh
dovy new xor
cd xor
```

## Train a network

Put this in `src/main.dovy`. It trains a two-layer network on XOR with Adam and mean squared error, then a classifier with cross-entropy and SGD with momentum:

```kotlin dovy
import tensor.{Tensor, tensor}
import ml.{Sequential, Linear, Tanh, ReLU, Adam, SGD, mse, crossEntropy}

fun main() {
    let x: Tensor<f32> = tensor([f32(0), f32(0), f32(0), f32(1), f32(1), f32(0), f32(1), f32(1)], [4, 2])
    let y: Tensor<f32> = tensor([f32(0), f32(1), f32(1), f32(0)], [4, 1])
    let net = Sequential([Linear(2, 8, seed = 1), Tanh(), Linear(8, 1, seed = 2)])
    let adam = Adam(net.parameters(), rate = f32(0.05))
    var first = f32(0)
    var last = f32(0)
    for epoch in 0..<500 {
        let loss = mse(net.forward(x), y)
        if epoch == 0 {
            first = loss.value
        }
        last = loss.value
        net.backward(loss.grad)
        adam.step()
    }
    print(first > f32(0.1))
    print(last < f32(0.001))
    print(net.forward(x).map({ v -> if v > f32(0.5) { f32(1) } else { f32(0) } }).toList())

    // Two classes, cross-entropy on the logits.
    let classifier = Sequential([Linear(2, 16, seed = 3), ReLU(), Linear(16, 2, seed = 4)])
    let sgd = SGD(classifier.parameters(), rate = f32(0.1), momentum = f32(0.9))
    let labels = [0, 1, 1, 0]
    var end = f32(0)
    for epoch in 0..<300 {
        let loss = crossEntropy(classifier.forward(x), labels)
        end = loss.value
        classifier.backward(loss.grad)
        sgd.step()
    }
    print(end < f32(0.05))
    print(classifier.forward(x).argmax(1).toList())
    print(net.parameters().count)
}
```

```text
true
true
[0, 1, 1, 0]
true
[0, 1, 1, 0]
4
```

```sh
dovy run --release
```

What happens:

- `Sequential` chains layers; `forward` computes the prediction.
- `mse` and `crossEntropy` return a `Loss` with its `value` and the gradient of the prediction, `grad`.
- `net.backward(loss.grad)` runs the backward pass through the layers, and `adam.step()` updates the parameters and clears their gradients.
- Every random initialisation takes a `seed`, so a run repeats exactly.

## Next

- Write the model as plain functions and let the compiler write its gradients: [Automatic differentiation](automatic-differentiation.md).
- Batches, schedules and mixed precision: [Training](training.md).
- The [AI tutorial](../../tutorials/13-artificial-intelligence.md) walks through a first model step by step.

Every complete program on this page is also in the [AI and numerical computing guide](../../docs/13-ai-and-numbers.md), where the compiler's test suite runs it and checks its output.

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
