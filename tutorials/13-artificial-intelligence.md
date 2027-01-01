# Artificial intelligence

**Level 13 · Advanced.** Tensors, gradients the compiler writes, and training a network.

> **Under development.** Dovy-AI, the AI half of Dovy, is being built now (Phase 5 of the roadmap). Tensors on the CPU, compiled automatic differentiation and the `ml` package work today and run below; GPU kernels, more layers and the benchmarks against PyTorch are coming. This page grows with them.

Dovy's AI stack is written in Dovy and compiled ahead of time: no Python runtime, no framework to install. Tensors, gradients and training loops are ordinary Dovy code.

```kotlin dovy
import dovy.ai.tensor.{Tensor, tensor, matrix}
import dovy.ai.ml.{Sequential, Linear, Tanh, Adam, mse}
import dovy.math.diff.{grad, valueAndGrad}

// A line through noisy points: the loss of a slope and an intercept.
@Differentiable
fun lineLoss(w: Tensor<f64>, b: Tensor<f64>, x: Tensor<f64>, y: Tensor<f64>): f64 {
    let error = x @ w + b - y
    return (error * error).mean().item()
}

fun main() {
    // Tensors: shapes, broadcasting and matrix products.
    let a: Tensor<f64> = matrix([[1.0, 2.0], [3.0, 4.0]])
    print(a.shape)
    print((a @ a.t).toRows())
    print((a + 10.0).sum(0).toList())

    // Gradient descent with gradients the compiler writes.
    let x: Tensor<f64> = matrix([[0.0], [1.0], [2.0], [3.0]])
    let y: Tensor<f64> = matrix([[1.1], [2.9], [5.2], [6.8]])
    var w: Tensor<f64> = matrix([[0.0]])
    var b: Tensor<f64> = tensor([0.0], [1])
    for step in 0..<300 {
        let (dw, db, _, _) = grad(lineLoss)(w, b, x, y)
        w = w - dw * 0.05
        b = b - db * 0.05
    }
    let (loss, _) = valueAndGrad(lineLoss)(w, b, x, y)
    print("slope ${w.item() > 1.9 and w.item() < 2.0}, intercept ${b.item() > 1.0 and b.item() < 1.2}, loss ${loss < 0.03}")

    // A small network learns XOR with the ml package.
    let bits: Tensor<f32> = tensor([f32(0), f32(0), f32(0), f32(1), f32(1), f32(0), f32(1), f32(1)], [4, 2])
    let xor: Tensor<f32> = tensor([f32(0), f32(1), f32(1), f32(0)], [4, 1])
    let net = Sequential([Linear(2, 8, seed = 1), Tanh(), Linear(8, 1, seed = 2)])
    let adam = Adam(net.parameters(), rate = f32(0.05))
    for epoch in 0..<500 {
        let loss = mse(net.forward(bits), xor)
        net.backward(loss.grad)
        adam.step()
    }
    print(net.forward(bits).map({ v -> if v > f32(0.5) { f32(1) } else { f32(0) } }).toList())
}
```

```text
[2, 2]
[[5, 11], [11, 25]]
[24, 26]
slope true, intercept true, loss true
[0, 1, 1, 0]
```

## Tensors

`Tensor<T>` is an n-dimensional array of `f32`, `f64`, `f16`, `bf16` or `Int`, from the `tensor` package. `matrix`, `tensor(values, shape)`, `zeros`, `ones` and `randn` make them. Arithmetic broadcasts like NumPy's (`a + 10.0` adds to every element), `@` is the matrix product, `.t` the transpose, and `sum`, `mean`, `max`, `softmax`, `relu`, `exp` and `tanh` do what their names say, on the whole tensor or along an axis.

## Gradients the compiler writes

`@Differentiable` asks the compiler to write the derivatives of a function. `grad(lineLoss)` is then a function giving the gradient of the loss with respect to each parameter (here the data's too, which the loop ignores with `_`), and `valueAndGrad` gives the loss too. The derivatives are generated as Dovy code when the program is compiled, so they are type-checked and optimized like the rest, and they run through `if` expressions, `var`s and `for` loops. The loop above fits a line to four points by gradient descent.

## The `ml` package

`ml` has the layers (`Linear`, `Conv2d`, `MultiHeadAttention`, `LayerNorm` and more), losses (`mse`, `crossEntropy`), optimizers (`SGD`, `Adam`, `AdamW`), mixed precision, data loading on fibers, and checkpoints in the safetensors format under PyTorch's names. Above, a network of two layers learns the XOR table.

## Coming next

GPU kernels with `@Kernel` for CUDA and Metal, more layers written as differentiable functions, and the reference models trained against PyTorch, with the results published, losses included. The [roadmap](../spec/roadmap.md) tracks it.

Previous: [Multithreading](12-multithreading.md) · Next: [User interfaces with Dovy-UI](14-user-interfaces.md).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
