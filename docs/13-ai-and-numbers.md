# AI and numerical computing

> **Under development.** Dovy-AI is being built now (Phase 5 of the roadmap). What this page shows works and is tested today: CPU tensors, SIMD, compiled automatic differentiation, the `ml` package and data-parallel training. GPU kernels (`@Kernel` for CUDA, ROCm, Metal, Vulkan and WebGPU) and more layers are coming.

Dovy's numerical stack is written in Dovy and compiled ahead of time, so a model is ordinary code: type-checked, optimized and shipped as one executable, with no Python runtime. The [AI tutorial](../tutorials/13-artificial-intelligence.md) walks through a first model. Every complete program on this page is part of the compiler's test suite.

## Tensors

`Tensor<T>` is an n-dimensional array of `f32`, `f64`, `f16`, `bf16` or `Int`. Arithmetic broadcasts like NumPy's, `@` is the matrix product, views such as `.t`, `slice` and `row` copy nothing, and reductions work on the whole tensor or along an axis. `.npy` files load and save with `loadNpy`, `openNpy` (row by row) and `saveNpy`.

```kotlin dovy
import dovy.ai.tensor.{Tensor, matrix, vector, tensor, ones, randn, arange, eye}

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

**Chains of operations.** An expression of several element-wise operations on `f32` tensors, such as `(x * w + bias).tanh() - x`, is computed in one pass: the compiler writes one function for it, and no tensor is made in between. On a device's tensors (`gpu.tensor`), the whole expression is one kernel, launched once. There is nothing to mark, and the results are those of the operations one by one. Write the chain as one expression: an intermediate result with a name of its own is a tensor of its own. A function whose body is one such expression joins in: with `fun affine(x: Tensor<f32>, a: f32, b: f32): Tensor<f32> = x * a + b`, `affine(x, 2.0, 1.0).tanh()` is one pass too.

When loops and conditions of the program decide the operations, `deferred` records them and computes them together: `var y = deferred(x)`, then `y = y * k + bias` as often as the program likes, then `y.value()`. What is read twice is computed once. It is for tensors on the CPU.

```kotlin dovy
import dovy.ai.tensor.{Tensor, vector}

fun update(x: Tensor<f32>, w: Tensor<f32>, bias: f32): Tensor<f32> = (x * w + bias).relu() - x

fun main() {
    let x = vector([f32(1), f32(-2), f32(0.5)])
    let w = vector([f32(2), f32(0.25), f32(-1)])
    print(update(x, w, 0.5).toList())
}
```

```text
[1.5, 2, -0.5]
```

**Fused functions.** Mark a function `@Fused` and its whole body, its `let`s included, runs as one loop over the elements, for `f64` tensors too. Its parameters are tensors of one shape and scalars of their element type (`f32` or `f64`), and its body is `let`s and one result made of `+`, `-`, `*`, `/`, number literals and the methods `exp`, `log`, `log1p`, `tanh`, `sqrt`, `sin`, `cos`, `abs`, `relu` and `neg`. A build that finds MLIR's tools (`mlir-opt` and `mlir-translate`) compiles the loop through MLIR into a kernel linked with the program. `dovy toolchain mlir` downloads them for your version of `dovy`, on Linux, macOS and Windows; or install LLVM with MLIR. They are looked for in `DOVY_MLIR`, in that download, on `PATH` and beside clang. Other builds and the interpreter run the same operations as a loop written in Dovy. Both give the same bytes. Compiled, a chain of arithmetic runs about four times faster than the tensor operations one by one; as a loop in Dovy it can be slower than they are.

```kotlin dovy
import dovy.ai.tensor.{Tensor, vector}

@Fused
fun gate(x: Tensor<f64>, w: Tensor<f64>, bias: f64): Tensor<f64> {
    let z = x * w + bias
    return z.relu() + z.neg().exp() / 4
}

fun main() {
    let x = vector([1.0, -2.0, 0.5])
    let w = vector([2.0, 0.25, -1.0])
    print(gate(x, w, 0.5).toList())
}
```

```text
[2.5205212496559746, 0.25, 0.25]
```

A function that returns a tuple of tensors computes them all in that one loop, and what they share only once:

```kotlin dovy
import dovy.ai.tensor.{Tensor, vector}

@Fused
fun rotated(x: Tensor<f64>, y: Tensor<f64>, angle: f64): (Tensor<f64>, Tensor<f64>) {
    let c = angle.cos()
    let s = angle.sin()
    return (x * c - y * s, x * s + y * c)
}

fun main() {
    let (x, y) = rotated(vector([1.0, 0.0]), vector([0.0, 2.0]), 0.0)
    print("${x.toList()} ${y.toList()}")
}
```

```text
[1, 0] [0, 2]
```

A result may end in `sum()` or `mean()`, added up in the same loop. A loss is then one pass that makes no tensor but its result, a tensor of no dimension with the bits `tensor`'s own `sum()` gives:

```kotlin dovy
import dovy.ai.tensor.{Tensor, vector}

@Fused
fun squaredError(x: Tensor<f64>, y: Tensor<f64>): Tensor<f64> {
    let d = x - y
    return (d * d).mean()
}

fun main() {
    print(squaredError(vector([1.0, 2.0]), vector([0.0, 4.0])).item())
}
```

```text
2.5
```

`sum` and `mean` also take an axis, written as a number, and `keep`: each row, or each column, is added up in the loop that computes its elements. All the sums of one function are along the same axis:

```kotlin dovy
import dovy.ai.tensor.{Tensor, matrix}

@Fused
fun distances(x: Tensor<f64>, y: Tensor<f64>): Tensor<f64> {
    let d = x - y
    return (d * d).sum(-1)
}

fun main() {
    let a = matrix([[1.0, 2.0], [3.0, 4.0]])
    let b = matrix([[0.0, 0.0], [3.0, 1.0]])
    print(distances(a, b).toList())
}
```

```text
[5, 9]
```

The tensors may be ragged, all with the same rows. What is computed for each element is a ragged tensor, and `rowSums()` and `rowMeans()` give one value (or one item) for each row:

```kotlin dovy
import dovy.ai.tensor.{RaggedTensor, Tensor, ragged, vector}

@Fused
fun weighted(x: RaggedTensor<f64>, w: RaggedTensor<f64>): (RaggedTensor<f64>, Tensor<f64>) {
    let p = x * w
    return (p, p.rowSums())
}

fun main() {
    let x = ragged([vector([1.0, 2.0, 3.0]), vector([4.0])])
    let w = ragged([vector([0.5, 0.25, 0.0]), vector([2.0])])
    let (products, sums) = weighted(x, w)
    print("${products.lengths} ${products.values.toList()} ${sums.toList()}")
}
```

```text
[3, 1] [0.5, 0.5, 0, 8] [1, 8]
```

## Neural networks: the ml package

`ml` has layers (`Linear`, `Conv1d`, `Conv2d`, `Conv3d` and the transposed convolutions, with dilation, groups, `padding = SAME` and the padding modes, `Unfold`, `Fold`, `PixelShuffle`, `PixelUnshuffle`, max, average, adaptive and power-average pooling in one to three dimensions, `MaxUnpool`, `Upsample` and `interpolate`, the padding layers, `BatchNorm1d/2d/3d`, `InstanceNorm1d/2d/3d`, `LayerNorm`, `GroupNorm`, `RMSNorm`, `LocalResponseNorm`, `Embedding` with `maxNorm` and sparse gradients for `SparseAdam`, `EmbeddingBag`, `MultiHeadAttention` with masks and cross-attention, `scaledDotProductAttention` with grouped-query heads, `GroupedQueryAttention` with rotary positions, sliding windows and a `KVCache` for generation, `TransformerEncoderLayer` and `TransformerDecoderLayer`, `RNN`, `GRU` and `LSTM` with their cells, bidirectional and over packed sequences of different lengths, positional embeddings, `Residual`, `Dropout`, the model tools `ModuleList`, `ModuleDict`, `Bilinear`, freezing, hooks, weight averaging and pruning, int8, int4 and FP8 quantization, the functions `normalize`, `cosineSimilarity`, `gridSample` and their kin, and the activations of `torch.nn` under their PyTorch names and arguments: `LeakyReLU(negativeSlope)`, `PReLU`, `ELU`, `SELU`, `Mish`, `Softplus`, `Hardswish`, `Softmax(dim)`, `LogSoftmax(dim)`, `GLU(dim)`, `SwiGLU`, `GeGLU` and the rest, each also a function, `leakyRelu(x)`, `logSoftmax(x, dim)`), initializers (`xavierUniform`, `kaimingNormal`, `orthogonal` and others), losses (`mse`, `crossEntropy` with class weights and label smoothing, `l1`, `smoothL1`, `nll`, `kl`, `binaryCrossEntropyWithLogits`, `ctc`, the margin losses, `focal`, `dice` and the rest of `torch.nn`'s, each giving the gradients of its inputs), optimizers (`SGD` with momentum, `Adam`, `AdamW`, `RMSprop`, `NAdam`, `RAdam`, `Lion`, `LAMB`, `LBFGS` and the rest of `torch.optim`, with its rate schedules: `StepLR`, `CosineAnnealingLR`, `OneCycleLR`, `ReduceLROnPlateau` and others), mixed precision with a loss scaler, and data loaders over files.

```kotlin dovy
import dovy.ai.tensor.{Tensor, tensor}
import dovy.ai.ml.{Sequential, Linear, Tanh, ReLU, Adam, SGD, mse, crossEntropy}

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

`forward` and `backward` keep a layer's last call only. To apply one layer several times before running back, as a step of a recurrence does, `apply` returns each call's output with its own pullback, and a `Tape` runs a chain of them back:

```kotlin dovy
import dovy.ai.ml.{Linear, Tanh, Sequential, Tape, mse}
import dovy.ai.tensor.{Tensor, tensor}

fun main() {
    let step = Sequential([Linear(2, 2, seed = 1), Tanh()])
    let x: Tensor<f32> = tensor([0.5, -1.0], [1, 2])
    let tape = Tape()
    var h = x
    for i in 0..<4 {
        h = tape.apply(step, h)
    }
    let loss = mse(h, tensor([0.0, 1.0], [1, 2]))
    let dx = tape.backward(loss.grad)
    print(dx.shape)
    print(step.parameters()[0].grad.shape)
}
```

```text
[1, 2]
[2, 2]
```

Weights saved by PyTorch load into a Dovy model with `ml.loadTorch(model, "model.safetensors")`, which maps PyTorch's parameter names to the layers'. Names that do not line up one to one are mapped too: `nn.MultiheadAttention` packs query, key and value into one `in_proj_weight`, which `loadTorch` splits:

```kotlin dovy
import dovy.ai.tensor.{Tensor, randn}
import dovy.ai.ml.{MultiHeadAttention, saveTensors, loadTorch, fromTorch}
import dovy.fs

fun main() {
    let packed = randn<f32>([12, 4], seed = 1)
    let bias = randn<f32>([12], seed = 2)
    let out = randn<f32>([4, 4], seed = 3)
    let outBias = randn<f32>([4], seed = 4)
    let tensors: List<(String, Tensor<f32>)> = [
        ("in_proj_weight", packed),
        ("in_proj_bias", bias),
        ("out_proj.weight", out),
        ("out_proj.bias", outBias),
    ]
    let path = "torch_names_test.safetensors"
    saveTensors(tensors, path).ok() ?? fail("save")
    let attention = MultiHeadAttention(4, 2, seed = 9)
    match loadTorch(attention, path) {
        Ok(_) -> print("loaded")
        Err(e) -> print(e.message)
    }
    print(attention.key.weight.value.toList() == packed.slice(0, 4, 8).contiguous().toList())
    print(attention.value.bias.value.toList() == bias.slice(0, 8, 12).contiguous().toList())
    print(attention.output.weight.value.toList() == out.toList())
    let names = fromTorch(["layers.0.self_attn.in_proj_bias": bias]).keys.sorted()
    print(names)
    _ = fs.remove(path)
}
```

```text
loaded
true
true
true
[layers.0.self_attn.key.bias, layers.0.self_attn.query.bias, layers.0.self_attn.value.bias]
```


## Gradients the compiler writes

`@Differentiable` asks the compiler to write the reverse-mode derivative of a function, as Dovy code generated at compile time.

| Call | Gives |
|---|---|
| `grad(f)` | The gradient with respect to each parameter; `grad(f, wrt = (0, 1))` only for those positions, so frozen weights cost nothing |
| `valueAndGrad(f)` | The value and the gradient |
| `vjp(f)` | The pullback, for tensor results |
| `jvp(f)` | Forward mode: the value and the derivative along one direction, cheaper when there are few inputs |
| `jacobian(f)` | Every partial derivative of a function of one parameter |
| `valueAndStep(loss, optimizer)` | A whole training step: each gradient goes to the optimizer as soon as it is ready, so they are never all held at once |

**What it differentiates.** Branches, `var`s, `for` and `while` loops with `break` and `continue` (a branch may hold a loop, declare `var`s and `break` from inside further `if`s), and tensor operations: broadcasting, matrix products (batched ones too, as in attention over heads), reductions, `softmax`, activations (`relu`, `tanh`, `gelu`, and `geluExact` through `erf`), the elementary functions of each element (`exp`, `log`, `log1p`, `sqrt`, `sin`, `cos`, `asinh`, `abs`), reshapes, slices, indexing and scatter-style writes (as embedding tables need). Piecewise functions go through `abs`, `clamp(low, high)`, `atLeast(k)`, `atMost(k)`, `maximum(other)`, `minimum(other)` and `select(mask, a, b)` (`torch.where`; `where` is a keyword), with the subgradients PyTorch uses; a mask such as `x.above(0.0)` is a constant. On scalars, `x.erf()`, `x.abs()`, `x.exp()`, `x.asinh()`, `x.log1p()` and the other elementary functions work as methods, and `min`, `max` and `clamp` as functions. A scalar may stand on either side of a tensor operator (`f32(1) - x`), and a tensor made from constants (`zeros<f32>([b, n])`) may be built inside the function. `ml.huber` and `ml.huberLoss` give the Huber loss, and `ml.GELU(exact = true)` the erf form of GELU, PyTorch's default. It also goes through tensors sharded over a cluster, with the collectives differentiated as their transposes. Package `ml`'s layers and losses (`linear`, `gelu`, `layerNorm`, `attention`, `crossEntropyLoss`...) are `@Differentiable` too, so a model built from them needs no backward pass of its own.

**Writing a derivative by hand.** `@Derivative(of = f)` on a function that returns `f`'s value and its pullback supplies the derivative, as `ml.conv2d` does.

**Memory.**

- The pullback keeps only the forward values its derivatives read; the rest is freed when the forward pass ends.
- `@Checkpoint` on a block keeps only its result and recomputes the rest in the backward pass.
- `@MemoryBudget(bytes = 50_000_000)` on a training function lets the compiler choose what to keep: the blocks slowest to recompute, as many as fit the budget.
- Optimizers (`ml.SGD`, `ml.Adam`) update weights in place, and gradients are summed and cleared in place, so a training step allocates no new tensors for parameters, gradients or optimizer state.

```kotlin dovy
import dovy.math.diff
import dovy.math.diff.{grad, valueAndGrad}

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

Gradients of tensor functions work the same way. Below, a two-layer network learns XOR from the gradients `valueAndGrad` gives for its four weight tensors, with no backward pass written anywhere; a recurrent loop over a `var` is differentiated through its iterations; and a curve with one input and three outputs gets its derivative in forward mode with `jvp`, and its Jacobian:

```kotlin dovy
import dovy.math.diff.{grad, valueAndGrad, vjp, jacobian, jvp}
import dovy.ai.tensor.{Tensor, tensor, vector, randn}
import dovy.ai.ml.{Sequential, Linear, Tanh}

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

A model's parameters can be grouped in a `value` whose fields are scalars, tensors or other such values. The gradient of a value parameter is then a value of the same type, field for field, and a value (or one of its value fields, or a constructor call) passes whole to another `@Differentiable` function:

```kotlin dovy
import dovy.math.diff.{grad}
import dovy.ai.tensor.{Tensor, tensor, vector}

value Dense(weight: Tensor<f64>, bias: Tensor<f64>)

value Net(hidden: Dense, out: Dense)

@Differentiable
fun dense(d: Dense, x: Tensor<f64>): Tensor<f64> = x @ d.weight + d.bias

@Differentiable
fun netLoss(n: Net, x: Tensor<f64>): f64 = dense(n.out, dense(n.hidden, x).tanh()).sum().item()

fun main() {
    let net = Net(
        Dense(tensor([0.5, -0.25, 0.75, 0.1], [2, 2]), vector([0.0, 0.1])),
        Dense(tensor([0.3, -0.6], [2, 1]), vector([0.05])),
    )
    let g = grad(netLoss, wrt = (0))(net, tensor([1.0, -2.0], [1, 2]))
    print(g.hidden.weight.shape)
    print(g.out.bias.toList())
}
```

```text
[2, 2]
[1]
```

The other transforms take values too: `jvp(netLoss)(net, x, dnet, dx)` takes a tangent of type `Net`, `jacobian` of a function of one value gives a value whose fields are the jacobians by each field, and `valueAndStep(netLoss, opt, wrt = (0))` hands the optimizer the value's tensors in the order of its fields.

A network of any depth takes its layers' weights as a `List<Tensor>`. Its gradient is a list of the same length. In the body, such a list is looped over (`for w in ws`), read by index (`ws[i]`) or passed whole to another `@Differentiable` function:

```kotlin dovy
import dovy.math.diff.{grad}
import dovy.ai.tensor.{Tensor, tensor}

@Differentiable
fun deep(ws: List<Tensor<f64>>, x: Tensor<f64>): f64 {
    var h = x
    for w in ws {
        h = (h @ w).tanh()
    }
    return h.sum().item()
}

fun main() {
    let ws = [tensor([0.5, -0.25, 0.75, 0.1], [2, 2]), tensor([0.3, -0.6, 0.2, 0.4], [2, 2]), tensor([0.1, 0.2], [2, 1])]
    let g = grad(deep, wrt = 0)(ws, tensor([1.0, -2.0], [1, 2]))
    print("${g.count} ${g[2].shape}")
}
```

```text
3 [2, 1]
```

`ml`'s own layers are `@Differentiable` functions too, so a model can be written with them alone. The program below checks the compiled gradients of each against the layer's hand-written backward pass, then trains a classifier written with `linear`, `gelu` and `crossEntropyLoss`, and a small convolutional one whose `conv2d` and `maxPool2d` get their derivatives from `@Derivative`:

```kotlin dovy
import dovy.ai.ml.{linear, gelu, sigmoid, layerNorm, attention, mseLoss, crossEntropyLoss}
import dovy.ai.ml.{Linear, LayerNorm, GELU, Sigmoid, Tanh, Sequential, mse, crossEntropy}
import dovy.math.diff.{jvp}
import dovy.ai.ml.{conv2d, maxPool2d, Conv2d, ReLU, MaxPool2d, Flatten, Parameter, Adam}
import dovy.ai.tensor.{Tensor, tensor, randn}

@Differentiable
fun twoLayers(x: Tensor<f32>, w1: Tensor<f32>, b1: Tensor<f32>, w2: Tensor<f32>, b2: Tensor<f32>, y: Tensor<f32>): f32 =
    mseLoss(linear(linear(x, w1, b1).tanh(), w2, b2), y)

@Differentiable
fun normalized(x: Tensor<f32>, g: Tensor<f32>, b: Tensor<f32>, seed: Tensor<f32>): f32 =
    (layerNorm(x, g, b) * seed).sum().item()

@Differentiable
fun attended(q: Tensor<f32>, k: Tensor<f32>, v: Tensor<f32>): f32 = (attention(q, k, v, f32(0.5)) * q).sum().item()

@Differentiable
fun classify(x: Tensor<f32>, w1: Tensor<f32>, b1: Tensor<f32>, w2: Tensor<f32>, b2: Tensor<f32>, y: Tensor<f32>): f32 =
    crossEntropyLoss(linear(gelu(linear(x, w1, b1)), w2, b2), y)

@Differentiable
fun cnn(x: Tensor<f32>, cw: Tensor<f32>, cb: Tensor<f32>, lw: Tensor<f32>, lb: Tensor<f32>, y: Tensor<f32>): f32 {
    let h = maxPool2d(conv2d(x, cw, cb, 1, 1).relu(), 2, 2)
    return crossEntropyLoss(linear(h.reshaped([2, 18]), lw, lb), y)
}

fun main() {
    let x: Tensor<f32> = randn([4, 3], seed = 1)
    let y: Tensor<f32> = randn([4, 2], seed = 2)
    let model = Sequential([Linear(3, 5, seed = 3), Tanh(), Linear(5, 2, seed = 4)])
    let loss = mse(model.forward(x), y)
    model.backward(loss.grad)
    let p = model.parameters()
    let (value, g) = valueAndGrad(twoLayers)(x, p[0].value, p[1].value, p[2].value, p[3].value, y)
    print("mlp ${near(value, loss.value)} ${same(g.1, p[0].grad)} ${same(g.2, p[1].grad)} ${same(g.3, p[2].grad)} ${same(g.4, p[3].grad)}")

    let seed: Tensor<f32> = randn([4, 3], seed = 5)
    let gelus = GELU()
    let (gv, gelusBack) = vjp(gelu)(x)
    print("gelu ${same(gv, gelus.forward(x))} ${same(gelusBack(seed), gelus.backward(seed))}")
    let sigmoids = Sigmoid()
    let (sv, sigmoidsBack) = vjp(sigmoid)(x)
    print("sigmoid ${same(sv, sigmoids.forward(x))} ${same(sigmoidsBack(seed), sigmoids.backward(seed))}")

    let norm = LayerNorm(3)
    norm.forward(x)
    let dx = norm.backward(seed)
    let (nx, ng, nb, _) = grad(normalized)(x, norm.weight.value, norm.bias.value, seed)
    print("layerNorm ${same(nx, dx)} ${same(ng, norm.weight.grad)} ${same(nb, norm.bias.grad)}")

    let logits: Tensor<f32> = randn([4, 3], seed = 6)
    let ce = crossEntropy(logits, [0, 2, 1, 2])
    let (cv, (cl, _)) = valueAndGrad(crossEntropyLoss)(logits, oneHot([0, 2, 1, 2], 3))
    print("crossEntropy ${near(cv, ce.value)} ${same(cl, ce.grad)}")

    let k: Tensor<f32> = randn([5, 3], seed = 7)
    let v: Tensor<f32> = randn([5, 3], seed = 8)
    let (aq, ak, av) = grad(attended)(x, k, v)
    print("attention ${same(aq, numeric(0, x, k, v))} ${same(ak, numeric(1, x, k, v))} ${same(av, numeric(2, x, k, v))}")

    let images: Tensor<f32> = randn([2, 1, 6, 6], seed = 9)
    let net = Sequential([Conv2d(1, 2, 3, padding = 1, seed = 10), ReLU(), MaxPool2d(2), Flatten(), Linear(18, 3, seed = 11)])
    let ceNet = crossEntropy(net.forward(images), [2, 0])
    net.backward(ceNet.grad)
    let q = net.parameters()
    let (cnnValue, cg) = valueAndGrad(cnn)(images, q[0].value, q[1].value, q[2].value, q[3].value, oneHot([2, 0], 3))
    print("cnn ${near(cnnValue, ceNet.value)} ${same(cg.1, q[0].grad)} ${same(cg.2, q[1].grad)} ${same(cg.3, q[2].grad)} ${same(cg.4, q[3].grad)}")
    // Forward mode through the functions: the derivative along random
    // directions for the weights, none for the inputs and targets.
    let fx: Tensor<f32> = randn([4, 2], seed = 40)
    let fy = oneHot([0, 1, 1, 0], 2)
    let (w1, b1, w2, b2): (Tensor<f32>, Tensor<f32>, Tensor<f32>, Tensor<f32>) = (randn([8, 2], seed = 41), randn([8], seed = 42), randn([2, 8], seed = 43), randn([2], seed = 44))
    let (t1, t2, t3, t4): (Tensor<f32>, Tensor<f32>, Tensor<f32>, Tensor<f32>) = (randn([8, 2], seed = 45), randn([8], seed = 46), randn([2, 8], seed = 47), randn([2], seed = 48))
    let (fv, ft) = jvp(classify)(fx, w1, b1, w2, b2, fy, fx.zerosLike(), t1, t2, t3, t4, fy.zerosLike())
    let (_, fg) = valueAndGrad(classify)(fx, w1, b1, w2, b2, fy)
    let dot = (fg.1 * t1).sum().item() + (fg.2 * t2).sum().item() + (fg.3 * t3).sum().item() + (fg.4 * t4).sum().item()
    print("jvp ${near(fv, classify(fx, w1, b1, w2, b2, fy))} ${near(ft, dot)}")
    train()
    trainAdam()
}

// The same network, its values held in `Parameter`s and stepped by Adam
// with the compiled gradients.
fun trainAdam() {
    let x: Tensor<f32> = tensor([f32(0), f32(0), f32(0), f32(1), f32(1), f32(0), f32(1), f32(1)], [4, 2])
    let y = oneHot([0, 1, 1, 0], 2)
    let p = [Parameter(randn([8, 2], seed = 21)), Parameter(randn([8], seed = 22)), Parameter(randn([2, 8], seed = 23)), Parameter(randn([2], seed = 24))]
    let adam = Adam(p, rate = f32(0.05))
    var losses: List<f32> = []
    for _ in 0..<200 {
        let (l, d) = valueAndGrad(classify)(x, p[0].value, p[1].value, p[2].value, p[3].value, y)
        losses.add(l)
        adam.stepWith([d.1, d.2, d.3, d.4])
    }
    print("adam ${losses[0] > f32(0.5)} ${losses[losses.count - 1] < f32(0.05)}")
}

// Four points of two classes each side of a line, learned by a network
// of two layers written with the functions alone.
fun train() {
    let x: Tensor<f32> = tensor([f32(0), f32(0), f32(0), f32(1), f32(1), f32(0), f32(1), f32(1)], [4, 2])
    let y = oneHot([0, 1, 1, 0], 2)
    var w1: Tensor<f32> = randn([8, 2], seed = 11)
    var b1: Tensor<f32> = randn([8], seed = 12)
    var w2: Tensor<f32> = randn([2, 8], seed = 13)
    var b2: Tensor<f32> = randn([2], seed = 14)
    var first = f32(0)
    var last = f32(0)
    for step in 0..<300 {
        let (l, d) = valueAndGrad(classify)(x, w1, b1, w2, b2, y)
        if step == 0 {
            first = l
        }
        last = l
        w1 = w1 - d.1 * f32(0.5)
        b1 = b1 - d.2 * f32(0.5)
        w2 = w2 - d.3 * f32(0.5)
        b2 = b2 - d.4 * f32(0.5)
    }
    print("trained ${first > f32(0.5)} ${last < f32(0.05)}")
}

fun oneHot(labels: List<Int>, classes: Int): Tensor<f32> {
    var out: List<f32> = []
    for l in labels {
        for c in 0..<classes {
            out.add(if c == l { f32(1) } else { f32(0) })
        }
    }
    return tensor(out, [labels.count, classes])
}

// The gradient of `attended` for its argument `which`, by central
// differences in `f64` around the `f32` values.
fun numeric(which: Int, q: Tensor<f32>, k: Tensor<f32>, v: Tensor<f32>): Tensor<f32> {
    let h = f32(0.001)
    let at = [q, k, v][which]
    var out: List<f32> = []
    for i in 0..<at.count {
        var up = at.toList()
        var down = at.toList()
        up[i] = up[i] + h
        down[i] = down[i] - h
        let args = { t: Tensor<f32> -> if which == 0 { attended(t, k, v) } else if which == 1 { attended(q, t, v) } else { attended(q, k, t) } }
        let d = f64(args(tensor(up, at.shape))) - f64(args(tensor(down, at.shape)))
        out.add(f32(d / (2.0 * f64(h))))
    }
    return tensor(out, at.shape)
}

fun near(a: f32, b: f32): Bool {
    let d = f64(a) - f64(b)
    let scale = if f64(b) < 0.0 { 1.0 - f64(b) } else { 1.0 + f64(b) }
    return d < 0.001 * scale and d > -0.001 * scale
}

fun same(a: Tensor<f32>, b: Tensor<f32>): Bool {
    let (l, r) = (a.toList(), b.toList())
    for i in 0..<l.count {
        if not near(l[i], r[i]) {
            return false
        }
    }
    return a.shape == b.shape
}
```

```text
mlp true true true true true
gelu true true
sigmoid true true
layerNorm true true true
crossEntropy true true
attention true true true
cnn true true true true true
jvp true true
trained true true
adam true true
```

## Loading data

`Batches` cuts a dataset into batches; `each` gathers the next batches on a fiber while the body trains on the current one, so reading and decoding overlap the arithmetic. Tensors cross fibers like other values. `openNpy` and `FileBatches` read files larger than memory row by row.

```kotlin dovy
import dovy.ai.tensor.{Tensor, arange, randn}
import dovy.ai.ml.{Sequential, Linear, Tanh, Adam, Batches, mse}

fun train(prefetched: Bool): List<f32> {
    let steps: Tensor<f32> = arange(40)
    let xs = (steps / f32(40)).reshaped([20, 2])
    let ys = xs.sum(1, keep = true)
    let data = Batches(xs, ys, 6, seed = 5)
    let net = Sequential([Linear(2, 8, seed = 1), Tanh(), Linear(8, 1, seed = 2)])
    let adam = Adam(net.parameters(), rate = f32(0.01))
    for epoch in 0..<20 {
        if prefetched {
            data.each(prefetch = 2) { bx, by ->
                let loss = mse(net.forward(bx), by)
                net.backward(loss.grad)
                adam.step()
            }
        } else {
            for (bx, by) in data.next() {
                let loss = mse(net.forward(bx), by)
                net.backward(loss.grad)
                adam.step()
            }
        }
    }
    return net.forward(xs).toList()
}

fun main() {
    // The same batches in the same order: the same weights.
    print(train(true) == train(false))

    // Products computed on other fibers.
    let a: Tensor<f32> = randn([16, 16], seed = 1)
    let b: Tensor<f32> = randn([16, 16], seed = 2)
    let left = async { a @ b }
    let right = async { b @ a }
    let ab = await left
    let ba = await right
    print(ab.toList() == (a @ b).toList())
    print(ba.toList() == (b @ a).toList())
    print(ab.shape)
}
```

```text
true
true
true
[16, 16]
```

## Mixed precision

`layer.autocast(Precision.Bf16)` (or `F16`) runs a layer's matrix products on operands rounded to half precision, accumulates in `f32` and rounds the result once, while parameters and gradients stay `f32`. A `LossScaler` keeps small `f16` gradients from flushing to zero.

```kotlin dovy
import dovy.ai.tensor.{Tensor, randn}
import dovy.ai.ml.{Sequential, Linear, ReLU, MultiHeadAttention, Conv2d, Adam, Precision, product, mse}

fun largest(t: Tensor<f32>): f32 = t.map({ v -> if v < f32(0) { -v } else { v } }).max().item()

fun main() {
    let a = randn<f32>([3, 5], seed = 1)
    let b = randn<f32>([5, 2], seed = 2)
    let exact = a @ b
    let half = product(a, b, Precision.Bf16)
    let rounded = (a.toBf16().toF32() @ b.toBf16().toF32()).toBf16().toF32()
    print(half.toList() == rounded.toList())
    print(half.toList() == exact.toList())
    print(largest(exact - half) < f32(0.05))
    print(largest(exact - product(a, b, Precision.F16)) < f32(0.01))

    // The same network trained in each precision.
    let x = randn<f32>([64, 4], seed = 3)
    let y = x.sum(1, keep = true)
    var losses: List<f32> = []
    for precision in [Precision.F32, Precision.Bf16, Precision.F16] {
        let net = Sequential([Linear(4, 16, seed = 1), ReLU(), Linear(16, 1, seed = 2)])
        net.autocast(precision)
        let adam = Adam(net.parameters(), rate = f32(0.01))
        var last = f32(0)
        for step in 0..<300 {
            let loss = mse(net.forward(x), y)
            last = loss.value
            net.backward(loss.grad)
            adam.step()
        }
        losses.add(last)
    }
    print(losses[0] < f32(0.01))
    print(losses[1] < f32(0.05) and losses[2] < f32(0.02))
    print(losses[0] != losses[1])

    // Attention and convolution compute their products in half too.
    let attention = MultiHeadAttention(8, 2, seed = 1)
    let t = randn<f32>([2, 3, 8], seed = 4)
    let full = attention.forward(t)
    attention.autocast(Precision.Bf16)
    let low = attention.forward(t)
    print(low.shape)
    print(largest(full - low) < f32(0.1) and full.toList() != low.toList())
    print(attention.backward(low).shape)
    let conv = Conv2d(2, 3, 3, padding = 1, seed = 5)
    conv.autocast(Precision.F16)
    let image = randn<f32>([1, 2, 4, 4], seed = 6)
    print(conv.forward(image).shape)
    print(conv.backward(conv.forward(image)).shape)
}
```

```text
true
false
true
true
true
true
true
[2, 3, 8]
true
[2, 3, 8]
[1, 3, 4, 4]
[1, 2, 4, 4]
```

## Training on a GPU

`onDevice(model, dev)` copies a model's parameters to a GPU and gives the same model there. Its tensors are `DeviceTensor`s, a type of their own, so the compiler refuses to mix one with a `Tensor` on the CPU. A training step runs entirely on the device: the clipping (`maxNorm`) and the optimizer are kernels too, and only reading `loss.value` waits for the result.

```kotlin dovy
import dovy.ai.gpu.{Device}
import dovy.ai.gpu.tensor.{DeviceIds, crossEntropy}
import dovy.ai.ml.{Linear, ReLU, Sequential}
import dovy.ai.ml.device.{DeviceAdam, onDevice}
import dovy.ai.tensor.{Tensor, randn}

fun main(): Result<Unit> {
    let dev = Device.best()?                 // CUDA, ROCm, Metal, else the CPU
    let model = Sequential([Linear(8, 32, seed = 1), ReLU(), Linear(32, 3, seed = 2)])
    let net = onDevice(model, dev)?
    let optimizer = DeviceAdam(net.parameters(), rate = 0.01, maxNorm = 1.0)
    let x: Tensor<f32> = randn([16, 8], seed = 3)
    let labels = DeviceIds(List.generate(16) { it % 3 }, [16], dev)
    let before = crossEntropy(net.forwardFrom(x), labels).value
    for _ in 0..<30 {
        let loss = crossEntropy(net.forwardFrom(x), labels)
        net.backwardParameters(loss.grad)
        optimizer.step()
    }
    print(crossEntropy(net.forwardFrom(x), labels).value < before)
    net.pull()                               // the trained weights, back in `model`
    print(model.forward(x).shape)
    Ok(Unit)
}
```

```text
true
[16, 3]
```

Every layer of the chapter has a form there, recurrent ones, normalizations and convolutions of any kind included, but for quantization-aware training: `onDevice` gives an `Err` for a model that holds one. For a model whose parts you call yourself, put them in a `ModuleDict` and ask for each: `(net.part("decoder") as? DeviceDecoder)` has `decode(target, memory)`, and a `DeviceRecurrent` has `run(x, lengths = [7, 4])` for sequences of several lengths. `net.save("model.safetensors")` and `net.load(...)` write and read the same file as `ml.save` and `ml.load`, so a model trained on a GPU loads on the CPU and back.

When a batch does not fit, `dev.useMixedPrecision(kept = true)` before training keeps what the backward pass reads in `bf16`, half the size. Parameters, gradients and the optimizer stay `f32`, the gradients change by less than 1%, and a step takes a little longer for the copies:

```kotlin dovy
import dovy.ai.gpu.{Device}
import dovy.ai.ml.{Linear, ReLU, Sequential}
import dovy.ai.ml.device.{onDevice}
import dovy.ai.tensor.{Tensor, randn}

fun main(): Result<Unit> {
    let dev = Device.best()?
    dev.useMixedPrecision(kept = true)
    let net = onDevice(Sequential([Linear(8, 32, seed = 1), ReLU(), Linear(32, 3, seed = 2)]), dev)?
    let x: Tensor<f32> = randn([16, 8], seed = 3)
    let y = net.forwardFrom(x)               // the layers keep their inputs in bf16
    net.backwardParameters(y)
    print(dev.keepsBf16)
    Ok(Unit)
}
```

```text
true
```

`x.to(dev)` (from `gpu.tensor`) copies a tensor of your own to the device, the operations of `Tensor` work on the copy, and `toCpu()` brings a result back. Without a GPU `Device.best()` is the CPU, where the kernels give the same results far slower than `Tensor` does: train with the model itself there. The kernels run on Vulkan and through a stand-in for Metal in the tests; they have not been measured on a real GPU yet. `sh bench/ai/gpu/run.sh` times them on yours, beside PyTorch.

## Parallel and distributed training

`dataParallel` splits each batch over workers, one model replica each, and combines their gradients weighted by their rows, so the result equals training on the whole batch. The `ml.distributed` package does the same across the nodes of a cluster, and `ml.cluster.DataParallel` is the trainer built on it: every node's share runs at once, the rows of a node lost during a step run again on the others, a node that joins takes a share from the next step, and `save` and `resume` checkpoint the run ([Parallel and distributed](../ai/docs/parallel-and-distributed.md)).

```kotlin dovy preview
import dovy.ai.ml.{Linear, ReLU, Sequential, Layer, mse, SGD, dataParallel}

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

The losses are the same as one model trained on the whole batch, whether the batch is split over 4 workers or over more workers than it has rows:

```kotlin dovy
import dovy.ai.ml.{Linear, ReLU, Sequential, Layer, mse, SGD, dataParallel}
import dovy.ai.tensor.{tensor}

fun net(): any Layer = Sequential([Linear(3, 8, seed = 1), ReLU(), Linear(8, 1, seed = 2)])

fun main() {
    var xs = List<f32>()
    var ys = List<f32>()
    for i in 0..<64 {
        let a = f32(i % 7) / f32(7)
        let b = f32(i % 5) / f32(5)
        let c = f32(i % 3) / f32(3)
        xs.addAll([a, b, c])
        ys.add(a * f32(2) - b + c * c)
    }
    let x = tensor(xs, [64, 3])
    let y = tensor(ys, [64, 1])
    // One model on the whole batch.
    let single = net()
    let sgd = SGD(single.parameters(), rate = f32(0.1))
    var singleLosses = List<f32>()
    for step in 0..<20 {
        for p in single.parameters() {
            p.zeroGrad()
        }
        let l = mse(single.forward(x), y)
        single.backward(l.grad)
        sgd.step()
        singleLosses.add(l.value)
    }
    // The same training split over 4 workers.
    var parallelLosses = List<f32>()
    dataParallel({ -> net() }, { p, t -> mse(p, t) }, workers = 4) { dp ->
        let opt = SGD(dp.model.parameters(), rate = f32(0.1))
        for step in 0..<20 {
            for p in dp.model.parameters() {
                p.zeroGrad()
            }
            parallelLosses.add(dp.step(x, y))
            opt.step()
        }
    }
    var worst: f32 = f32(0)
    for i in 0..<20 {
        let raw = singleLosses[i] - parallelLosses[i]
        let d = if raw < f32(0) { -raw } else { raw }
        if d > worst {
            worst = d
        }
    }
    print("${singleLosses[0]} ${worst < f32(1e-5)}")
    // Three rows over eight workers: three workers get a row each.
    let few = x.slice(0, 0, 3).contiguous()
    let fewTargets = y.slice(0, 0, 3).contiguous()
    let one = net()
    let expected = mse(one.forward(few), fewTargets).value
    dataParallel({ -> net() }, { p, t -> mse(p, t) }, workers = 8) { dp ->
        let got = dp.step(few, fewTargets)
        let raw = got - expected
        let d = if raw < f32(0) { -raw } else { raw }
        print("${dp.workers} ${d < f32(1e-6)}")
    }
}
```

```text
2.513622 true
8 true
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

```kotlin dovy
import dovy.math.{Decimal, Rounding}

fun main() {
    let a = Decimal.parse("19.99") ?? return
    let b = Decimal.parse("0.01") ?? return
    print(a + b)
    print(a * 3)
    print((Decimal.parse("0.1") ?? a) + (Decimal.parse("0.2") ?? a))
    print(Decimal.of(1) / Decimal.of(3))
    print(Decimal.of(2) / Decimal.of(3))
    print(Decimal.of(10) / Decimal.of(4))
    print(Decimal.parse("1.50") == Decimal.parse("1.5"))
    print(Decimal.parse("2.5")?.round(0))
    print(Decimal.parse("3.5")?.round(0))
    print(Decimal.parse("-2.5")?.round(0, Rounding.HalfUp))
    print(Decimal.parse("2.345")?.format(2))
    print(Decimal.parse("7")?.format(2))
    print(Decimal.parse("1e-3"))
    print(Decimal.parse("12e2"))
    print(Decimal.parse("-0.000"))
    print(Decimal.parse("1.") )
    print(a > b)
    print(Decimal.of(1) / Decimal.of(8))
}
```

```text
20
59.97
0.3
0.3333333333333333333333333333333333
0.6666666666666666666666666666666667
2.5
true
2
4
-3
2.34
7.00
0.001
1200
0
null
true
0.125
```

## Random numbers

`math.Random` gives numbers for simulations, sampling, games and tests. Given a seed, it gives the same numbers on every machine and in every build (it is xoshiro256**, a fixed algorithm); without one it draws a seed from the system and keeps it in `startSeed`, so a run that went wrong can be repeated. It is never for secrets: keys and tokens come from `crypto.random`.

```kotlin dovy
import dovy.math.{Random}

fun main() {
    let dice = Random(seed = 7)
    print([dice.between(1, 7), dice.between(1, 7), dice.between(1, 7)])
    print(dice.shuffled(["ada", "bob", "cy"]))
    print(dice.pick(List<String>()))
    let again = Random(seed = 7)
    print(again.between(1, 7))
    let any = Random()
    print(Random(seed = any.startSeed).long() == any.long())
}
```

```text
[1, 3, 1]
[cy, ada, bob]
null
1
true
```

`below(n)` and `between(from, until)` give every whole number of the range as often, `double()` a number in [0, 1), `bool(chance)`, `gaussian(mean, deviation)`, `sample(items, count)` and `bytes(count)` the rest. In a test, `test.random(seed)` seeds every `Random()` made without a seed ([Testing](14-testing.md)).

## Python libraries

When a model or library only exists in Python, Dovy calls it directly with a pinned interpreter: see [Interoperability](15-interoperability.md). For NumPy, the `python.numpy` package gives a typed `NdArray`: a `Tensor` goes to NumPy without a copy with `numpy.fromTensor(t)`, and comes back with `numpy.toTensor<f64>(a)` (see [Typed NumPy](15-interoperability.md#typed-numpy)). `dovy migrate --from python` translates Python code into Dovy.

## Pitfalls

- **Only `@Differentiable` functions are differentiated.** A plain function called from one is a constant to the compiler and gets no gradient; mark it, or give it a derivative with `@Derivative(of = f)`. `Int` parameters are constants as well.
- **`grad` needs a scalar result.** For a function that returns a tensor, take its `vjp` and give the pullback a tangent, or reduce it first with `sum()` or `mean()`.
- **Check gradients by finite differences once.** A hand-written `@Derivative` is trusted as written; compare it with central differences, as the programs above do, before training with it.
- **Seed every random tensor.** `randn` and the layers take a `seed`, so a run can be repeated exactly; a model that trains on one seed and not on another is usually a learning rate problem.
- **Watch the learning rate before the model.** A loss that becomes `NaN` within a few steps nearly always means the steps are too large for the initial weights.
- **`f16` overflows past 65504.** Keep parameters, gradients and losses in `f32` and let autocast round the operands only; use `bf16` when values range widely and `f16` with a `LossScaler`.
- **Workers share nothing.** `dataParallel` builds one replica per worker from the function you give it, so build the model inside that function rather than capturing one.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
