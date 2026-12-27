# Tensors

`Tensor<T>` is an n-dimensional array of `f32`, `f64`, `f16`, `bf16` or `Int`, in the `tensor` package. It is written in Dovy and runs on the CPU, with its inner loops on Dovy's SIMD lanes; the [`gpu` package](gpu.md) puts tensors on a GPU. Large matrix products pack their operands into panels and run a register-tiled kernel on every core, choosing AVX-512 or AVX2 and FMA lanes from the CPU the program is built for (`--cpu`, read through `Target.cpuHas`). They read transposed and strided views (`.t`, attention heads split out of features) through their steps, without copying them first; `exp`, `tanh`, GELU and `softmax` of `f32` tensors run on vector polynomials.

## Making tensors

| Call | Gives |
|---|---|
| `tensor(values, shape)` | A tensor from a flat list and a shape |
| `vector(values)`, `matrix(rows)`, `scalar(v)` | One, two or zero dimensions |
| `zeros(shape)`, `ones(shape)`, `full(shape, v)`, `eye(n)` | Filled tensors |
| `arange(n)` | 0 to n - 1 |
| `randn(shape, seed)`, `uniform(shape, seed)` | Random, from a seed |
| `loadNpy(path)`, `openNpy(path)` | NumPy `.npy` files, whole or row by row |

## Operations

Arithmetic broadcasts like NumPy's; `@` is the matrix product, batched over leading dimensions; views such as `.t`, `slice` and `row` copy nothing; reductions (`sum`, `mean`, `max`, `min`, `argmax`) work on the whole tensor or along an axis, with `keep` to keep the reduced axis; `softmax`, `relu`, `tanh` and the other activations are methods. `scaledSoftmax(scale, causal)` scales and masks attention scores and takes their softmax in one pass, and `softmaxBackward(grad, scale)` gives its gradient.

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

## Precision

`f16` and `bf16` tensors store half-precision values and accumulate in `f32`. `toF32()`, `toBf16()` and `toF16()` convert. See [Training](training.md#mixed-precision) for mixed-precision training.

## Sharing between fibers

Tensors are values that cross fibers like any other: a product can run on another fiber with `async { a @ b }`, and data loaders hand batches from a loading fiber to the training one ([Training](training.md)).

## Files

`saveNpy(t, path)` and `loadNpy<f32>(path)` write and read `.npy` files; `openNpy(path)` reads one row at a time, for datasets larger than memory. Checkpoints use safetensors ([Layers and models](layers-and-models.md#checkpoints)).

## Planned

> **Planned.** Tensors through the MLIR backend (the `dovy.tensor` and `dovy.kernel` dialects), with fusion of element-wise chains into their producers, ragged tensors, and tensors on GPU devices ([GPU](gpu.md)). Shapes checked in types are a research item of the specification.

Every complete program on this page is also in the [AI and numerical computing guide](../../docs/13-ai-and-numbers.md), where the compiler's test suite runs it and checks its output.

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.

## Ragged tensors

A `RaggedTensor<T>` is a batch of rows of different lengths (sequences, token lists) held as one tensor of all their items and the offsets where each row starts, with no padding. `ragged(rows)` builds one, `fromPadded(batch, lengths)` cuts a dense batch back to its rows, and `padded(to)` and `mask(to)` give the dense batch and its mask. Arithmetic and `matmul(w)` run once over every item, as one tensor; `rowSums`, `rowMeans`, `rowMax`, `lastItems` and `softmax` run per row; `raggedAttention(q, k, v, heads, causal)` attends within each row only, so no padding is computed and no mask is needed.

```kotlin dovy preview
import tensor.{matrix, ragged, raggedAttention}

fun main() {
    let r = ragged([matrix([[1.0, 2.0], [3.0, 4.0], [5.0, 6.0]]), matrix([[7.0, 8.0]])])
    print(r.lengths)              // [3, 1]
    print(r.rowSums().toList())   // [9, 12, 7, 8]
    print(r.padded().shape)       // [2, 3, 2]
    print(raggedAttention(r, r, r, heads = 2).values.shape)
}
```
