# Automatic differentiation

`@Differentiable` asks the compiler to write a function's reverse-mode derivative, as Dovy code generated at compile time and optimized with the rest of the program. There is no tape recorded at run time and no graph built by tracing.

> New to derivatives? [What is differentiation?](gradients-explained.html) explains differentiation, derivatives, gradients and backpropagation with no prior mathematics and live charts, then what Dovy does differently from PyTorch.

## In plain words

Training a model means nudging each of its weights so that its error goes down. The derivative of the error with respect to a weight says which way to nudge it, and how much.

Automatic differentiation computes those derivatives exactly, from the program itself. It applies the chain rule to each operation the program performs.

PyTorch, by default, records every operation in a graph while the model runs. Afterwards, it walks that graph backwards to get the derivatives.

Dovy works differently: the compiler writes the backward function as ordinary code, before the program runs, and optimizes it with the rest. Nothing is recorded at run time, and no graph is kept in memory.

**Reverse mode** (`grad`, `valueAndGrad`, `vjp`) walks back once from a single loss and gives the derivatives of all the parameters. This is what training needs.

**Forward mode** (`jvp`) suits the opposite case: functions with few inputs and many outputs.

`wrt` leaves out the gradients you don't need, such as those of frozen layers.

`valueAndStep` updates each weight as soon as its gradient is ready, so the gradients of a large model never all sit in memory at once.

## The calls

| Call (`math.diff`) | Gives |
|---|---|
| `grad(f)` | A function returning the gradient with respect to each parameter; `f` must return a scalar |
| `valueAndGrad(f)` | The value and the gradients |
| `vjp(f)` | The value and its pullback, for functions returning a tensor |
| `jvp(f)` | Forward mode: the value and the derivative along a tangent, in one pass |
| `jacobian(f)` | Every partial derivative of a function of one parameter |
| `valueAndStep(f, optimizer)` | A whole training step: each gradient handed to the optimizer as soon as the backward pass completes it ([Memory](memory.md)) |

`wrt = (0, 1)` on `grad`, `valueAndGrad`, `vjp` and `valueAndStep` asks for the gradients of those parameters only; the backward pass then computes nothing for the others, so inputs and frozen weights cost no time.

## Scalars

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

## Tensors

Derivatives run through `if` expressions, `var`s and `for` loops, and through tensor operations: broadcasting, matrix products, reductions, `softmax`, activations, reshapes and slices, rows read by index, single elements, `concatenated`, and writes at indices. Below, a two-layer network learns XOR from the gradients `valueAndGrad` gives for its four weight tensors, with no backward pass written anywhere; a recurrent loop is differentiated through its iterations; and a curve gets its derivative in forward mode with `jvp`, and its Jacobian:

```kotlin dovy
import math.diff.{grad, valueAndGrad, vjp, jacobian, jvp}
import tensor.{Tensor, tensor, vector, randn}
import ml.{Sequential, Linear, Tanh}

// Two layers and a squared error: the compiler writes the gradient
// with respect to all four weight tensors.
@Differentiable
fun xorLoss(x: Tensor<f32>, w1: Tensor<f32>, b1: Tensor<f32>, w2: Tensor<f32>, b2: Tensor<f32>): f32 {
    let hidden = (x @ w1.t + b1).tanh()
    let err = hidden @ w2.t + b2 - targets()
    return (err * err).mean().item()
}

fun inputs(): Tensor<f32> = tensor([f32(0), f32(0), f32(0), f32(1), f32(1), f32(0), f32(1), f32(1)], [4, 2])
fun targets(): Tensor<f32> = tensor([f32(0), f32(1), f32(1), f32(0)], [4, 1])

// A loop over a `var`: the pullback runs the iterations backwards.
@Differentiable
fun recurrent(h0: Tensor<f64>, w: Tensor<f64>): f64 {
    var h = h0
    for _ in 0..<3 {
        h = (h @ w).tanh() + h * 0.5
    }
    return h.sum().item()
}

// A curve with one input and three outputs: forward mode suits it.
@Differentiable
fun curve(t: f64): Tensor<f64> = (vector([1.0, 2.0, 3.0]) * t).tanh() * t

fun main() {
    // Start from the weights `ml` would give these layers.
    let p = Sequential([Linear(2, 8, seed = 1), Tanh(), Linear(8, 1, seed = 2)]).parameters()
    var w1 = p[0].value
    var b1 = p[1].value
    var w2 = p[2].value
    var b2 = p[3].value
    let rate = f32(0.1)
    for step in 0..<300 {
        let (loss, g) = valueAndGrad(xorLoss)(inputs(), w1, b1, w2, b2)
        if step == 0 {
            print("first loss above 1: ${loss > f32(1)}")
        }
        w1 = w1 - g.1 * rate
        b1 = b1 - g.2 * rate
        w2 = w2 - g.3 * rate
        b2 = b2 - g.4 * rate
    }
    print("after 300 steps below 0.001: ${xorLoss(inputs(), w1, b1, w2, b2) < f32(0.001)}")

    let h0: Tensor<f64> = randn([2, 3], seed = 5)
    let w: Tensor<f64> = randn([3, 3], seed = 6)
    let (gh, gw) = grad(recurrent)(h0, w)
    print("${gh.shape} ${gw.shape}")

    let (value, tangent) = jvp(curve)(0.4, 1.0)
    let j = jacobian(curve)(0.4)
    print("${value.shape} ${tangent.shape} ${j.shape}")
}
```

```text
first loss above 1: true
after 300 steps below 0.001: true
[2, 3] [3, 3]
[3] [3] [3]
```

## Functions of the ml package

`ml` gives its layers and losses as `@Differentiable` functions too: `linear`, `gelu`, `sigmoid`, `layerNorm`, `attention`, `mseLoss` and `crossEntropyLoss`. A model written with them gets its gradients from `grad` with no backward pass of its own, and importing such a function brings its derivatives along.

## Supplying a derivative

`@Derivative(of = f)` on a function `g` that returns `f`'s value and its pullback supplies `f`'s derivative by hand. This is how `ml.conv2d` and `ml.maxPool2d` are differentiated. An `Int` parameter, such as a stride, is a constant with no gradient.

## Across devices

A `ShardedTensor` or `PerDevice` parameter gets a gradient on the same devices, and the collectives (`allGather`, `reduceScatter`, `allReduce`, `broadcast`) are differentiated as their transposes ([Parallel and distributed](parallel-and-distributed.md)).

## Pitfalls

- **Only `@Differentiable` functions are differentiated.** A plain function called from one is a constant to the compiler; mark it, or give it a derivative with `@Derivative(of = f)`.
- **`grad` needs a scalar result.** For a function returning a tensor, use `vjp`, or reduce with `sum()` or `mean()` first.
- **Check a hand-written derivative by finite differences once** before training with it.

Every complete program on this page is also in the [AI and numerical computing guide](../../docs/13-ai-and-numbers.md), where the compiler's test suite runs it and checks its output.

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
