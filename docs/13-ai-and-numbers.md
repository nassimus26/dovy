# AI and numerical computing

> **Under development.** Dovy-AI is being built now (Phase 5 of the roadmap). What this page shows works and is tested today: CPU tensors, SIMD, compiled automatic differentiation, the `ml` package and data-parallel training. GPU kernels (`@Kernel` for CUDA, ROCm, Metal, Vulkan and WebGPU) and more layers are coming.

Dovy's numerical stack is written in Dovy and compiled ahead of time, so a model is ordinary code: type-checked, optimized and shipped as one executable, with no Python runtime. The [AI tutorial](../tutorials/13-artificial-intelligence.md) walks through a first model. Every complete program on this page is part of the compiler's test suite.

## Tensors

`Tensor<T>` is an n-dimensional array of `f32`, `f64`, `f16`, `bf16` or `Int`. Arithmetic broadcasts like NumPy's, `@` is the matrix product, views such as `.t`, `slice` and `row` copy nothing, and reductions work on the whole tensor or along an axis. `.npy` files load and save with `loadNpy`, `openNpy` (row by row) and `saveNpy`.

```kotlin dovy
import tensor.{Tensor, matrix, vector, tensor, ones, randn, arange, eye}

fun main() {
    // f32, sizes past the lanes, with a ragged tail.
    let a: Tensor<f32> = arange(30)
    let m = a.reshaped([3, 10])
    let w: Tensor<f32> = ones([10, 11])
    let p = m @ w
    print(p.shape)
    print(p.row(2))
    print(p.sum().item())
    // Broadcasting a row and a column.
    let col: Tensor<f64> = tensor([1.0, 2.0, 3.0], [3, 1])
    let row: Tensor<f64> = vector([10.0, 20.0])
    print(col + row)
    // Views: a transpose times itself, a slice.
    let x: Tensor<f64> = randn([4, 3], seed = 7)
    let g = x.t @ x
    print(g.shape)
    print((g - g.t).max().item() < 1e-12)
    print(m.slice(1, 2, 5))
    // Int tensors, argmax, mean along an axis.
    let n: Tensor<Int> = matrix([[3, 9, 1], [7, 2, 8]])
    print(n.argmax(1))
    print(n.max(0))
    let e: Tensor<f64> = eye(3)
    let v3: Tensor<f64> = vector([1.0, 2.0, 3.0])
    print(e @ v3)
    print(vector([1.0, 2.0]) @ vector([3.0, 4.0]))
    let s: Tensor<f64> = matrix([[1.0, 2.0, 3.0]]).softmax().sum(1)
    print(s)
    print(-n)
    print(n.relu())
    // Batched matrix products broadcast the leading dimension.
    let eight: Tensor<f64> = arange(8)
    let stack = eight.reshaped([2, 2, 2])
    let i2: Tensor<f64> = eye(2)
    print(stack @ i2)
}
```

```text
[3, 11]
Tensor[11]([245, 245, 245, 245, 245, 245, 245, 245, 245, 245, 245])
4785
Tensor[3, 2]([[11, 21], [12, 22], [13, 23]])
[3, 3]
true
Tensor[3, 3]([[2, 3, 4], [12, 13, 14], [22, 23, 24]])
Tensor[2]([1, 2])
Tensor[3]([7, 9, 8])
Tensor[3]([1, 2, 3])
11
Tensor[1]([0.9999999999999999])
Tensor[2, 3]([[-3, -9, -1], [-7, -2, -8]])
Tensor[2, 3]([[3, 9, 1], [7, 2, 8]])
Tensor[2, 2, 2]([[[0, 1], [2, 3]], [[4, 5], [6, 7]]])
```

## Neural networks: the ml package

`ml` has layers (`Linear`, `Conv2d`, pooling, `BatchNorm2d`, `LayerNorm`, `Embedding`, `MultiHeadAttention`, positional embeddings, `Residual`, `Dropout`, activations), losses (`mse`, `crossEntropy`), optimizers (`SGD` with momentum, `Adam`), mixed precision with a loss scaler, and data loaders over files.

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

Weights saved by PyTorch load into a Dovy model with `ml.loadTorch(model, "model.safetensors")`, which maps PyTorch's parameter names to the layers'.

## Gradients the compiler writes

`@Differentiable` asks the compiler to write the reverse-mode derivative of a function, as Dovy code generated at compile time. `grad(f)` gives the gradient with respect to each parameter, `valueAndGrad(f)` the value too, and `vjp(f)` the pullback for tensor results. Derivatives run through `if` expressions, `var`s and `for` loops, and through tensor operations: broadcasting, matrix products, reductions, `softmax` and activations. Package `ml` gives its layers and losses as `@Differentiable` functions as well (`linear`, `gelu`, `sigmoid`, `layerNorm`, `attention`, `mseLoss`, `crossEntropyLoss`), so a model written with them gets its gradients from `grad` with no backward pass of its own; importing such a function brings its derivatives along. `@Derivative(of = f)` on a function `g` that returns `f`'s value and its pullback supplies `f`'s derivative by hand, which is how `ml.conv2d` and `ml.maxPool2d` are differentiated; an `Int` parameter, such as a stride, is a constant with no gradient. `jacobian(f)` gives every partial derivative of a function of one parameter, and the optimizers' `stepWith(grads)` applies compiled gradients to `Parameter`s. `jvp(f)` is forward mode: given the parameters and a tangent for each, it returns the value and the derivative along that direction in one pass, which is cheaper than a gradient when a function has many outputs and few inputs.

```kotlin dovy
import math.diff
import math.diff.{grad, valueAndGrad}

@Differentiable
fun square(x: f64): f64 = x * x

@Differentiable
fun loss(w: f64, b: f64): f64 {
    let pred = w * 3.0 + b
    let err = pred - 2
    return square(err) + diff.exp(w) / 2
}

fun main() {
    let (dw, db) = grad(loss)(0.5, 1.0)
    print("${dw > 3.82 and dw < 3.83} $db")
    let (value, _) = valueAndGrad(loss)(0.5, 1.0)
    print(value > 1.07 and value < 1.08)
}
```

```text
true 1
true
```

## Parallel and distributed training

`dataParallel` splits each batch over workers, one model replica each, and combines their gradients weighted by their rows, so the result equals training on the whole batch. The `ml.distributed` package does the same across the nodes of a cluster.

```kotlin dovy preview
import ml.{Linear, ReLU, Sequential, Layer, mse, SGD, dataParallel}

fun net(): any Layer = Sequential([Linear(3, 8, seed = 1), ReLU(), Linear(8, 1, seed = 2)])

dataParallel({ -> net() }, { p, t -> mse(p, t) }, workers = 4) { dp ->
    let opt = SGD(dp.model.parameters(), rate = f32(0.1))
    for step in 0..<20 {
        for p in dp.model.parameters() {
            p.zeroGrad()
        }
        let loss = dp.step(x, y)
        opt.step()
    }
}
```

## SIMD

`Simd<T, N>` works on N lanes at once, with masks for the tail of a list, fused multiply-add and reductions; it compiles to the vector instructions of the target. Plain loops over lists are also vectorized by the optimizer, and `dovy build --release --explain` says which loops were.

```kotlin dovy
fun dot(a: List<f32>, b: List<f32>): f32 {
    var acc: Simd<f32, 8> = Simd.splat(0.0)
    var i = 0
    while i < a.count {
        let x: Simd<f32, 8> = Simd.loadPartial(a, i)
        let y: Simd<f32, 8> = Simd.loadPartial(b, i)
        acc = x.fma(y, acc)
        i += 8
    }
    return acc.sum()
}

fun clampAll(xs: inout List<f32>, lo: f32, hi: f32) {
    let low: Simd<f32, 4> = Simd.splat(lo)
    let high: Simd<f32, 4> = Simd.splat(hi)
    var i = 0
    while i < xs.count {
        let v: Simd<f32, 4> = Simd.loadPartial(xs, i)
        xs.storePartial(i, v.max(low).min(high))
        i += 4
    }
}

fun main() {
    let a: Simd<Int, 4> = Simd.of([1, 2, 3, 4])
    let b: Simd<Int, 4> = Simd.splat(10)
    print(a + b)
    print(a * b - a)
    print(-a)
    print("${a.sum()} ${a.product()} ${a.reduceMin()} ${a.reduceMax()} ${a.get(2)}")
    let m = a.gt(Simd.splat(2))
    print("$m ${m.any()} ${m.all()} ${m.trueCount()}")
    print(m.select(a, b))
    print(m & Mask.firstN(3))
    print(~m)
    var xs: List<f32> = [1.0, -5.0, 3.0, 9.0, 0.5, 7.0]
    clampAll(&xs, 0.0, 4.0)
    print(xs)
    print(dot([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]))
    let h: Simd<f16, 2> = Simd.of([f16(1.5), f16(2.0)])
    print((h * h).abs())
    print(a == Simd.of([1, 2, 3, 4]))
    var out: List<Int> = [0, 0, 0, 0, 0]
    out.store(1, a)
    print(out)
    let c: Simd<Int, 4> = Simd.load(out, 2)
}
```

```text
<11, 12, 13, 14>
<9, 18, 27, 36>
<-1, -2, -3, -4>
10 24 1 4 3
<false, false, true, true> true false 2
<10, 10, 3, 4>
<false, false, true, false>
<true, true, false, false>
[1, 0, 3, 4, 0.5, 4]
32
<2.25, 4>
true
[0, 1, 2, 3, 4]
```

## Exact numbers

`math` has `BigInt` for integers of any size and `Decimal` for exact decimal arithmetic (sums and products are exact, quotients carry 34 digits, with rounding modes), the types money and number theory need.

```kotlin dovy preview
import math.{Decimal, Rounding}

let a = Decimal.parse("19.99") ?? return
print(a + (Decimal.parse("0.01") ?? return))     // 20
print(Decimal.of(1) / Decimal.of(3))             // 0.3333333333333333333333333333333333
```

## Python libraries

When a model or library only exists in Python, Dovy calls it directly with a pinned interpreter: see [Interoperability](15-interoperability.md). `dovy migrate --from python` translates Python code into Dovy.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
