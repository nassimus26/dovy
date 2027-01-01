# 14. Numerics, mathematics and AI

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**. Section 14.8 is the only research topic; everything else is part of 1.0. The performance targets these features must meet, and the benchmark gates that check them on every release, are in [chapter 27](27-performance.md).

## 14.1 Goals

- Mathematical code should read like the mathematics.
- Existing scientific and machine-learning libraries must be usable from the first release, with their own operators and slicing.
- Plain loops over numbers must be fast, so that code does not have to be bent into library calls to perform, as it does in interpreted languages.
- Dovy must be the fastest practical language for mathematics and AI: vectors, tensors, GPU kernels and automatic differentiation are native, readable and first class, and existing GPU and ML libraries run through it at their full speed.

## 14.2 Operator overloading

Operator overloading is part of the language. The long-running debate about it is settled here in favour of mathematics: `a + b * c` on matrices, money, vectors, complex numbers and big integers reads better than `a.add(b.multiply(c))`, and is less error-prone.

The safeguards against abuse:

- An operator exists on a type only through its standard trait, so its meaning is documented in one place.
- The set of symbols is fixed, and so is precedence. Nobody can invent `<=>>` or make `+` bind tighter than `*`.
- `==` and `<` return `Bool` for every type that implements `Eq` and `Ord`. Only types that opt into element-wise comparison differ, and they cannot be used where `Eq` is required.

| Mathematics | Dovy | Trait |
|---|---|---|
| a + b, a − b, −a | `a + b`, `a - b`, `-a` | `Add`, `Sub`, `Neg` |
| a · b (element-wise or scalar), a / b | `a * b`, `a / b` | `Mul`, `Div` |
| AB (matrix product) | `a @ b` | `MatMul` |
| xⁿ | `x ** n` | `Pow` |
| a mod n | `a % n` | `Rem` |
| aᵢⱼ | `a[i, j]` | `Index` |
| a < b element-wise | `a < b` | `Compare` |

```kotlin dovy
value Complex(re: f64, im: f64) : Add, Sub, Mul, Div, Neg {
    fun add(o: Complex) = Complex(re + o.re, im + o.im)
    fun mul(o: Complex) = Complex(re * o.re - im * o.im, re * o.im + im * o.re)
    // ...
    pub get abs: f64 = sqrt(re ** 2 + im ** 2)
}

let z = (a + b) * c / -d
```

### Mixed operands and scalars on the left

```kotlin dovy
extend Matrix : Mul<f64, Matrix> { fun mul(k: f64) = scaled(k) }       // m * 2.0
extend f64 : Mul<Matrix, Matrix> { fun mul(m: Matrix) = m.scaled(self) } // 2.0 * m
```

A numeric literal adapts to the type the operator needs, so `2 * m` works for a matrix of `f64` without writing `2.0`.

### In-place updates

`a += b` calls `addAssign` when the type implements `AddAssign`, which lets a tensor update its buffer. Otherwise it means `a = a + b`, which the compiler still performs in place when `a`'s storage is not shared.

### Element-wise comparison

```kotlin dovy
let mask = scores > 0.5               // Tensor<Bool>
let kept = scores[mask]
if (a == b).all() { ... }             // whole-tensor equality is a method
```

**Status:** `@` and `@=` are implemented through the prelude's `MatMul` trait, with several right operands as for the other operators (4.7); numbers have no `@`, and on `dyn` values it calls Python's `__matmul__` (`run/matmul_operator.dovy`). `Compare` and element-wise comparisons of tensors are not compiled yet.

## 14.3 Indexing and slicing

```kotlin dovy
m[i, j]                   // one element
m[i]                      // row i
m[.., j]                  // column j
t[0..<3, .., 2]           // rows 0 to 2, every column, plane 2
t[1.., ..<5]              // open-ended ranges
t[(0..<10).step(2)]       // every second element
t[mask]                   // boolean mask
t[[0, 3, 4]]              // a list of indices
t[i, j] = 0.0             // assignment through IndexSet
t[.., 0] = column         // assigning a slice
```

An index list in brackets is passed to `Index.get` as a tuple. Each element may be an integer, a range, the full range `..`, a mask or a list, according to what the type's `Index` implementations accept.

## 14.4 Numeric types

| Type | Where | Purpose |
|---|---|---|
| `i8` to `i64`, `u8` to `u64`, `f32`, `f64` | Built in | Machine numbers |
| `f16`, `bf16` | Built in | Half-precision floats (IEEE 754 binary16 and bfloat16), for storage, vectors and mixed-precision training; arithmetic as in [25.9](25-semantics.md#259-floating-point) |
| `f8e4m3`, `f8e5m2` | `tensor` | 8-bit floats (OCP FP8), storage types for tensors and kernels; converted to a wider type for arithmetic |
| `BigInt` | `math` | Unbounded integers |
| `Decimal` | `math` | Exact decimal arithmetic, for money |
| `Rational` | `math` | Exact fractions |
| `Complex<T>` | `math` | Complex numbers over `f32` or `f64` |
| `Array<T, N>` | Built in | Fixed-size inline array |
| `Simd<T, N>`, `Mask<N>` | `math.simd` | Portable vector registers, stable from the first release; [27.5](27-performance.md#275-simd-portable-vectors-first-class-from-the-first-release) |
| `Random` | `math` | Seeded pseudo-random numbers, the same on every machine |
| `Tensor<T>` | `tensor` | N-dimensional arrays; 14.7 |

- `BigInt` and `Decimal` are written in Dovy in the `math` package (`src/std/math/`).
  - `BigInt` has the arithmetic operators (with an `Int` on either side), ordering, `divRem` (rounding toward zero, as on `Int`), `pow`, `gcd`, `abs`, `toInt()` (null when it does not fit) and `BigInt.parse`.
  - `Decimal` is `coefficient × 10^-scale`, kept without trailing zeros so that `1.50 == 1.5`. Sums, differences and products are exact. `/` keeps 34 significant digits, rounded half to even. `Decimal.parse` reads exponents from -6144 to 6144. `divide(other, digits, rounding)`, `round(digits, rounding)` and `format(digits)` choose the precision.
  - Status: done in every build. The number theory of the next point is done too, with Karatsuba multiplication and Knuth division. Not yet: `String.toDecimal` (use `Decimal.parse`), Toom-3, the number-theoretic transform and Newton division.
- **`BigInt` for number theory.** `modPow(exponent, modulus)`, `modInverse(modulus)` (null when there is none), `isProbablePrime()` (Baillie-PSW, then `rounds` of Miller-Rabin when asked), `sqrt()`, `bitLength`, `toBytes()` and `BigInt.fromBytes(bytes)` in big-endian order, and `BigInt.product(list)`, which multiplies by a balanced tree. Multiplication moves from the schoolbook method to Karatsuba (from 32 limbs of nine digits) and a number-theoretic transform (from 384 limbs, modulo three primes, up to 2^21 limbs of product; longer products are split by Karatsuba) as operands grow, operands of very different sizes are multiplied piece by piece, and division uses Knuth's algorithm, then Newton's method over that multiplication, so numbers of millions of bits stay practical. `BigInt` does not run in constant time: it is for arithmetic on public numbers, and secret keys stay in `crypto`.
- **Random numbers.** `math.Random(seed)` is xoshiro256** with its state filled from the seed by SplitMix64, so a seed gives the same numbers on every machine and in every build: `next()` (64 bits as `u64`), `long()`, `below(n)` (every value of `0..<n` as likely, by rejection), `between(from, until)`, `double()` (53 bits in [0, 1)), `doubleBetween`, `bool(chance)`, `gaussian(mean, deviation)` (Box-Muller), `bytes(count)`, `pick(items)` (null when empty), `shuffled(items)` (Fisher-Yates) and `sample(items, count)`. `Random()` draws its seed from the system's secure source without linking `crypto`, or under `test.random(seed)` from the test's sequence (19.7), and `startSeed` gives the seed back so a run can be repeated. It is not for secrets: `crypto.random` is. Tested by `run/math_random.dovy` against the reference algorithm, in every build and the reference interpreter. Not yet: `list.shuffled()` with the prelude's own generator, and other distributions (exponential, Poisson).
- The usual functions are methods of the float types in the prelude, so they need no import: `exp`, `exp2`, `expm1`, `log` (natural), `log2`, `log10`, `log1p`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `sinh`, `cosh`, `tanh`, `asinh`, `acosh`, `atanh`, `cbrt`, `sqrt`, `floor`, `ceil`, `round` (halves away from zero), `trunc`, `abs`, `pow(exponent)` (also `x ** y`), `atan2(x)` (`y.atan2(x)`, the angle of the point `(x, y)`) and `hypot(other)`, `gamma()`, `lnGamma()` (the logarithm of `|gamma()|`), `erf()` and `erfc()`, with the getters `isNaN`, `isInfinite` and `isFinite`. They are the C math library's functions, declared once in the prelude (`@Foreign`), so a program that declares one of them itself shares the same C function, and they give the same results compiled, in the reference interpreter and at compile time (`const HALF_PI = 1.0.atan2(0.0)`), where the compiler calls the same library. `math` provides the constants (`PI`, `TAU`, `E`, `SQRT2`, `LN2`, `LN10`) and the aliases `π` and `τ`.
- Status: `x.sqrt()` is one instruction on every target, on `f64`, `f32`, `f16` and `bf16`: correctly rounded, NaN for a negative number, a half computed in `f32` and rounded once. The other functions, `**` on floats and `math`'s constants are implemented on `f64` and `f32`, and on `f16` and `bf16` computed in `f32` and rounded once (`run/float_math.dovy`); every float type implements `Pow`, so `a ** b` in generic code bounded by `Pow` calls `pow` (`run/generic_pow.dovy`).
- `f64` and `f32` follow IEEE 754. `NaN` is not equal to itself; `x.isNaN` tests for it. The comparison operators follow IEEE 754 in direct and in generic code alike, and sorting uses the IEEE total order, so a list with NaNs still sorts; the full rules are in [25.9](25-semantics.md#259-floating-point).
- Generic numeric code is written against the `Number`, `Integer` and `Real` traits: `fun mean<T: Real>(xs: List<T>): T`.

## 14.5 Fast loops

```kotlin dovy
fun dot(a: List<f64>, b: List<f64>): f64 {
    require(a.count == b.count)
    var sum = 0.0
    for i in 0..<a.count {
        sum += a[i] * b[i]
    }
    sum
}
```

In a release build this compiles to a vectorized loop over two contiguous buffers, with the bounds checks removed by the `require`. A `List<Point>` or `List<Complex>` is equally flat. There is no boxing and no interpreter, so there is no reason to vectorize by hand.

**Status (vectorization).** The benchmark suite has an `autovec` suite of plain loops against the same loops in C (27.2).

- A loop that uses a list only through `get`, `set` and `count` checks the list once, before the loop. `saxpy` runs at 1.02x its C reference, down from 3.4x.
- Sums of integers vectorize and keep the overflow check exact. They run in blocks, and a block that might overflow runs again with checked additions, failing at the same element. `int-sum` went from 1.61x to 1.15x C.
- This covers `sum += term`, `xs.sum()`, `xs.sumOf { ... }` and sums over index ranges of up to four lists.
- Maximum, minimum and bitwise reductions vectorize too.

Not yet: sums with a condition, sums of floats (which must be added in order) and products.

`list.parallel().map { ... }` and `parMap` spread a computation over all cores with the safety rules of [chapter 11](11-concurrency.md).

## 14.6 Using NumPy and PyTorch

```kotlin dovy
import py "numpy" as np
import py "torch" as torch

fun normalize(x: np.NDArray<f64>): np.NDArray<f64> {
    let centered = x - x.mean(axis = 0)
    centered / (centered.std(axis = 0) + 1e-8)
}

let a = np.array([[1.0, 2.0], [3.0, 4.0]])
let b = a @ a.T + 2 * np.eye(2)
let col = b[.., 0]

let model = torch.nn.Linear(784, 10)
let loss = torch.nn.functional.cross_entropy(model(batch), labels)
loss.backward()
```

- **Operators forward to Python.** `+`, `@`, `**`, comparisons, indexing and slicing on a Python object call `__add__`, `__matmul__`, `__pow__`, `__lt__` and `__getitem__`. A Dovy range becomes a Python `slice`, `..` becomes `:`, and several indices become a tuple.
- **Typed where stubs exist.** When a Python package ships type stubs, Dovy generates typed bindings from them, so `x.mean(axis = 0)` is checked and completed in the editor. Without stubs, values are `dyn`.
- **No copies.** A `List<f64>`, an `Array` or a Dovy `Tensor` is passed to NumPy as a view of the same memory through the buffer protocol, and to PyTorch through DLPack. The view is read-only unless the argument is `inout`, and an array returned from Python stays a Python handle until it is converted. Who owns the memory, and when a copy is made after all, is in [15.9](15-interop.md#views-of-the-same-memory).
- **Keyword arguments** map to named arguments.
- **Python exceptions** become `Err(PyError)` at the boundary.
- **The interpreter lock.** Calls into Python take the interpreter lock on a dedicated thread; the other fibers keep running. With free-threaded Python builds, calls run in parallel.

Details of the bridge are in [chapter 15](15-interop.md).

## 14.7 Native tensors

The host type `Tensor<T>` has value semantics, copy-on-write storage, strided views and broadcasting. Device operations use `gpu.tensor.DeviceTensor`, currently for `f32` elements. The type tells you when data crosses the device boundary. Even the CPU backend of a `Device` uses this separate type.

```kotlin dovy
import dovy.ai.tensor.{Tensor, randn}
import dovy.ai.gpu.{Device}
import dovy.ai.gpu.tensor.{to}

fun main(): Result<Unit> {
    let dev = Device.best()?
    let x: Tensor<f32> = randn([64, 784], seed = 1)
    let w: Tensor<f32> = randn([784, 10], seed = 2)
    let y = x.to(dev) @ w.to(dev)
    print(y.toCpu().shape)
    Ok(Unit)
}
```

- Chains of element-wise operations and reductions are fused into one loop or one GPU kernel, with no temporaries.
- `RaggedTensor<T>` holds a batch of rows of different lengths (sequences, token lists, variable-size samples) as one buffer and one list of row offsets, without padding. Element-wise operations, reductions per row, matrix products against a dense tensor and attention accept it directly, and `ragged.padded(to = n)` and `Tensor.ragged(rows)` convert.
- Matrix products, convolutions and attention call the fastest library for the device: an optimized BLAS on the CPU, cuBLAS and cuDNN, rocBLAS and MIOpen, Metal Performance Shaders, oneDNN.
- Tensors share memory with NumPy and PyTorch through the buffer protocol and DLPack, on the CPU and the GPU.

Details are in [27.6](27-performance.md#276-tensors).

**Status (`tensor`).** The `tensor` package has `Tensor<T>` for `f32`, `f64`, `Int`, `f16` and `bf16` on the CPU.

- Row-major storage, shared copy-on-write. Views (`t`, `transposed`, `slice`, `row`, `reshaped`) copy nothing.
- NumPy's broadcasting for `+ - * /`, with `exp`, `log`, `tanh`, `sqrt`, `relu`, `softmax`, `sum`, `mean`, `max`, `min` and `argmax`, along an axis or over everything.
- `@` for vectors, matrices and stacks of matrices. A 512 x 512 `f32` product takes about 40 ms on one core.
- 16-bit types round as PyTorch does and accumulate in `f32`.
- `.npy` files are read and written, including reading rows on demand.
- `RaggedTensor<T>` for rows of different lengths.
- Tensors can be shared between fibers.

Not yet: GPUs, fusion, indexing with `[]`, element-wise comparisons and masks, BLAS for large products, and sharing memory with NumPy and PyTorch.

## 14.8 Shapes in types *(research)*

```kotlin dovy
fun forward(x: Tensor<f32, [B, 784]>, w: Tensor<f32, [784, 10]>): Tensor<f32, [B, 10]> = x @ w
```

With shapes as compile-time parameters, a mismatched matrix product is a compile error instead of a failure an hour into training. The design is open; it must not make simple code harder to write. Until it is settled, shapes are checked at run time when a tensor operation starts, and the compiler checks them already wherever they are constants.

## 14.9 GPU kernels and automatic differentiation

Both are part of 1.0.

- **GPU kernels.** A function marked `@Kernel` is written in ordinary Dovy and compiled for CUDA, ROCm, Metal, Vulkan and WebGPU by the same compiler. Existing GPU libraries are bound through the C interop and their device buffers are used directly. See [27.7](27-performance.md#277-gpu-programming).
- **Automatic differentiation.** `@Differentiable` on a function makes the compiler generate its derivative as a source transformation, optimized with the rest of the code. `grad`, `valueAndGrad`, `vjp` and `jvp` are in `math.diff`, and the `ml` package provides layers, optimizers and training on top. See [27.8](27-performance.md#278-automatic-differentiation).

**Status (`ml`).** The `ml` package trains networks on the CPU over `Tensor<f32>`.

- Layers: `Linear`, `ReLU`, `Tanh`, `GELU`, `SiLU`, `Sequential`, `Embedding` (with `padding`, a row kept at zero), `PositionalEmbedding`, `Residual`, `LayerNorm`, `GroupNorm`, `Dropout`, `Conv1d`, `Conv2d`, `ConvTranspose2d`, `PixelShuffle`, `BatchNorm2d`, `MaxPool2d`, `AvgPool2d`, `GlobalAvgPool`, `Flatten` and `MultiHeadAttention`. Shapes, weight layouts and parameter names follow PyTorch.
- Recurrent layers: `GRU` and `LSTM` (batch first, `layers` stacked, run back through time) and their steps `GRUCell` and `LSTMCell`, with PyTorch's gate order. `run(x)` gives the outputs and the last state; `runApply` its pullback.
- Attention over separate queries, keys and values: `attention.attend(q, k, v, mask)` and `attendApply` (whose pullback gives the three gradients), the mask added to the scores; `causalMask(n)` and `paddingMask(lengths, steps)` make the usual ones. `TransformerEncoderLayer` and `TransformerDecoderLayer` follow PyTorch's blocks (post-norm, or `normFirst = true`); the decoder takes two inputs, so it runs with `decode(target, memory)` and `decodeApply` (`run/ml_layers_more.dovy`).
- Initialization: `xavierUniform`, `xavierNormal`, `kaimingUniform`, `kaimingNormal`, `orthogonal`, `uniformInit`, `normalInit` and `constantInit` fill a `Parameter` in place, from a seed.
- Losses: `mse`, `crossEntropy` and `binaryCrossEntropy`.
- Optimizers: `SGD` (with momentum) and `Adam` (with weight decay), plus `clipGradients` and `cosineRate`.
- Checkpoints are safetensors files, so PyTorch and Hugging Face can read them.
- Data: `Batches` (shuffled from a seed, prefetched on a fiber) and `FileBatches` for `.npy` files larger than memory.
- Mixed precision: `F16` and `BF16` checkpoints, `LossScaler`, and `model.autocast(Precision.Bf16)`.
- Multi-task training: `gradients` and `projectConflicts` (PCGrad).
- Parallel training over the machine's cores with `dataParallel`, and across machines with remote tasks (29.10). Both give the same result as one model on the whole batch.
- A two-block transformer, a convolutional classifier and a small language model train in the tests.

Each layer writes its own backward pass until compiled derivatives (27.8) replace them behind the same layers.

`forward` and `backward` keep only a layer's last call. `layer.apply(x)` gives the output with that call's own pullback (`(y, back)`, `back(dy)` is `dx` and adds the parameters' gradients), so a layer can be applied several times before any call is run back, in any order: a step of a recurrence, an encoder shared by two inputs. `Tape` chains calls whose inputs are the previous outputs: `tape.apply(layer, x)`, `tape.record(pullback)` for any other step, `tape.addGrad(step, g)` for a loss on an intermediate output, then `tape.backward(dy)`. The package's layers keep exactly what their call needs; a layer of yours without its own `apply` runs `forward` on the call's input again before `backward`, exact when `forward` is deterministic (`run/ml_pullbacks.dovy`).

Not yet: half-precision storage of activations, fast convolution and attention kernels, and the rest of PyTorch's layers (14.10).

PyTorch and other frameworks remain usable through 14.6, for existing models and checkpoints; they are not required to train or serve a model.

## 14.10 The layer library: PyTorch's breadth

`ml` aims at the breadth of `torch.nn`, `torch.nn.functional` and `torch.optim`, under PyTorch's names and argument order, so a PyTorch model ports layer by layer and its checkpoint loads under the same parameter names. Each layer is ordinary Dovy over `Tensor<T>`: it runs on every device (CPU, CUDA, ROCm, Metal, Vulkan, WebGPU) through the portable kernels, and takes the vendor's fastest implementation where one exists (27.7, *Backend-specific operations*), with the same results within the tolerance of the precision.

**Has today.** `Linear`, `Conv1d`, `Conv2d`, `Conv3d`, `ConvTranspose1d`, `ConvTranspose2d`, `ConvTranspose3d` (with `dilation`, `groups` (depthwise), `padding = SAME`, the padding modes `Reflect`, `Replicate` and `Circular`, `useBias = false` and `outputPadding`; `run/ml_conv_options`), `Unfold`, `Fold`, `BatchNorm1d`, `BatchNorm2d`, `BatchNorm3d`, `SyncBatchNorm2d`, `InstanceNorm1d/2d/3d`, `LayerNorm`, `GroupNorm`, `RMSNorm`, `LocalResponseNorm` (`run/ml_norms`), `MaxPool1d/2d/3d`, `AvgPool1d/2d/3d` (with `padding`, `dilation`, `ceilMode`, `countIncludePad` and `divisorOverride`), `AdaptiveAvgPool1d/2d/3d`, `AdaptiveMaxPool1d/2d/3d`, `LPPool1d/2d`, `MaxUnpool1d/2d/3d`, `Upsample` and `interpolate` (nearest, linear, bilinear, bicubic, trilinear, `alignCorners`), `PixelUnshuffle`, `ZeroPad2d`, `ConstantPad2d`, `ReflectionPad1d/2d/3d`, `ReplicationPad1d/2d/3d`, `CircularPad2d` and `pad` (`run/ml_pooling`), `GlobalAvgPool`, `Flatten`, `PixelShuffle`, `Embedding` (with `maxNorm`, `scaleGradByFreq` and `sparse` gradients for `SparseAdam`), `EmbeddingBag`, `oneHot` (`run/ml_embeddings`), `PositionalEmbedding`, `MultiHeadAttention`, `scaledDotProductAttention` with grouped-query and multi-query heads, `RotaryEmbedding`, `alibiBias`, `slidingWindowMask`, `KVCache` and `GroupedQueryAttention` (`run/ml_attention_fused`), `TransformerEncoderLayer`, `TransformerDecoderLayer`, `RNN`, `GRU`, `LSTM` (each `bidirectional`, over `PackedSequence`s of different lengths: `packPadded`, `padPacked`, `packSequence`, `padSequence`; `run/ml_recurrent`), `RNNCell`, `GRUCell`, `LSTMCell`, `Dropout`, `ReLU`, `Tanh`, `GELU`, `SiLU`, `Sigmoid`, `Residual`, `Sequential`; the model tools `Identity`, `Bilinear`, `ModuleList`, `ModuleDict`, `freeze` and `trainable`, `Hooked`, `AveragedModel` (moving average and stochastic weight averaging) with `SWALR`, and pruning (`l1Unstructured`, `lnStructured`, `globalUnstructured`, `randomUnstructured`; `run/ml_model_tools`); quantization (`QuantizedTensor` per tensor, per channel and per group with PyTorch's min-max parameters, `QuantizedLinear` on int8 and int4 weights, `fakeQuantize`, `FakeQuantize` and `QATLinear` for quantization-aware training, FP8 E4M3 and E5M2 rounding and scaled products emulated in `f32`, `unpackInt4` for GPTQ and AWQ weights; `run/ml_quantization`); the functions `normalize`, `cosineSimilarity`, `pairwiseDistance`, `gumbelSoftmax`, `affineGrid`, `gridSample`, `dropout1d`, `dropout2d` and `dropout3d`, each with its pullback, and `functionalCall`, which runs a model on parameters given by name (`run/ml_functional_more`); the activations `LeakyReLU`, `PReLU`, `ELU`, `SELU`, `CELU`, `ReLU6`, `Hardtanh`, `Hardswish`, `Hardsigmoid`, `Mish`, `Softplus`, `Softsign`, `Tanhshrink`, `LogSigmoid`, `Softmax`, `LogSoftmax`, `Softmin`, `GLU`, `SwiGLU` and `GeGLU` (`a * silu(b)` and `a * gelu(b)` of the halves along `dim`), with the functions of the same names (`leakyRelu`, `logSoftmax`, `glu`...; `run/ml_activations`); tensor and sequence parallel layers (`ColumnLinear`, `RowLinear`, `ShardedAttention`); losses `mse`, `crossEntropy` (class weights, `ignoreIndex`, `labelSmoothing`), `binaryCrossEntropy`, `huber`, `l1`, `smoothL1`, `nll`, `kl`, `binaryCrossEntropyWithLogits` (`weight`, `posWeight`), `ctc`, `cosineEmbedding`, `marginRanking`, `tripletMargin`, `hingeEmbedding`, `multiLabelSoftMargin`, `poissonNll`, `gaussianNll`, `focal` and `dice`, with a `Reduction` (`Mean`, `Sum`, `BatchMean`) and the gradient of each input (`run/ml_losses`); `SGD`, `Adam`, `AdamW`, `RMSprop`, `Adagrad`, `Adadelta`, `Adamax`, `NAdam`, `RAdam`, `Lion`, `LAMB` and `LBFGS` (stepping with a closure), each checkpointing its state; `clipGradients`, `cosineRate`; the rate schedules `StepLR`, `MultiStepLR`, `ExponentialLR`, `CosineAnnealingLR`, `CosineAnnealingWarmRestarts`, `LinearLR`, `ConstantLR`, `PolynomialLR`, `LambdaLR`, `CyclicLR`, `OneCycleLR` (as `Schedule` objects over an optimizer's `Rated` rate) and `ReduceLROnPlateau` (`run/ml_optim`).

**To add, by family.**

| Family | Layers and functions |
|---|---|
| Convolution | Per-dimension kernels, strides and paddings (`(3, 1)`), and the fast unfolded path for the options above |
| Pooling and resizing | Fractional max pooling, `interpolate`'s `area` and `nearest-exact` modes, `antialias`, and per-dimension kernels |
| Normalization | Weight and spectral normalization |
| Attention and transformers | A fused kernel behind `scaledDotProductAttention` (it runs as two batched products around a softmax today), block-sparse masks, `Transformer`, `TransformerEncoder`, `TransformerDecoder`, mixture of experts (`MoE` with top-k routing and expert parallelism) |
| Recurrent | `dropout` between layers, and `LSTM`'s `proj_size` |
| Embeddings and sparse | Sparse gradients for `SGD` and `Adagrad` |
| Optimizers | A strong-Wolfe line search for `LBFGS`, parameter groups with their own rate and decay, a fused update across all parameters (one kernel) and an 8-bit optimizer state |
| Rate schedules | Chained schedules (`SequentialLR`, `ChainedScheduler`), and `OneCycleLR` and `CyclicLR` cycling momentum |
| Model tools | `model.to(device)`, and hooks that replace a layer's input or output |
| Quantization | FP8 matrix products on the device's FP8 units, reading GPTQ and AWQ checkpoint files directly |
| Functional | the layers that hold weights as functions taking them (`conv2d(x, weight, bias)`, `batchNorm(x, mean, var)`), 3-D `affineGrid` and `gridSample`, bicubic sampling |

Each entry comes with its backward pass (or `@Differentiable` code from which the compiler derives it), a test against PyTorch's output on the same inputs and weights, a checkpoint test under PyTorch's names, and a line in the PyTorch migration table. `dovy port` (14.6) maps each `torch.nn` class to its `ml` name.

**Status.** Planned, roadmap step 5.4, *Layer library at PyTorch's breadth*.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
