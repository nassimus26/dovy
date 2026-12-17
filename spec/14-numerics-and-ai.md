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

- `BigInt` and `Decimal` are written in Dovy in the `math` package (`std/math/`). `BigInt` has the arithmetic operators (with an `Int` on either side), ordering, `divRem` (division rounds toward zero and the remainder takes the dividend's sign, as on `Int`), `pow`, `gcd`, `abs`, `toInt()` (null when it does not fit) and `BigInt.parse`. `Decimal` is `coefficient × 10^-scale`, held without trailing zeros so that `==` compares numbers (`1.50 == 1.5`): sums, differences and products are exact, `/` keeps 34 significant digits (the precision of IEEE 754 decimal128) rounded half to even, `divide(other, digits, rounding)` chooses both, `round(digits, rounding)` takes the seven `Rounding` modes, and `format(digits)` writes a fixed number of decimals (`7.00`). Status: implemented in every build and the reference interpreter (`run/bigint.dovy`, checked against exact integer arithmetic, and `run/decimal.dovy`). The number theory of the next point is implemented too: `mod`, `modPow`, `modInverse`, `sqrt`, `isProbablePrime` (Baillie-PSW with optional Miller-Rabin rounds), `math.jacobi`, `bitLength`, `toBytes`, `toSignedBytes`, `fromBytes`, `fromSignedBytes` and `product`, with Karatsuba's multiplication from 32 limbs and Knuth's division (`run/bigint_number_theory.dovy`, `run/bigint_bytes.dovy`). Not yet: `String.toDecimal` (the prelude cannot reach `math` yet; `Decimal.parse` takes the same syntax), Toom-3, the number-theoretic transform, and division by Newton's method.
- **`BigInt` for number theory.** `modPow(exponent, modulus)`, `modInverse(modulus)` (null when there is none), `isProbablePrime()` (Baillie-PSW, then `rounds` of Miller-Rabin when asked), `sqrt()`, `bitLength`, `toBytes()` and `BigInt.fromBytes(bytes)` in big-endian order, and `BigInt.product(list)`, which multiplies by a balanced tree. Multiplication moves from the schoolbook method to Karatsuba (from 32 limbs of nine digits) and a number-theoretic transform (from 384 limbs, modulo three primes, up to 2^21 limbs of product; longer products are split by Karatsuba) as operands grow, operands of very different sizes are multiplied piece by piece, and division uses Knuth's algorithm, then Newton's method over that multiplication, so numbers of millions of bits stay practical. `BigInt` does not run in constant time: it is for arithmetic on public numbers, and secret keys stay in `crypto`.
- **Random numbers.** `math.Random(seed)` is xoshiro256** with its state filled from the seed by SplitMix64, so a seed gives the same numbers on every machine and in every build: `next()` (64 bits as `u64`), `long()`, `below(n)` (every value of `0..<n` as likely, by rejection), `between(from, until)`, `double()` (53 bits in [0, 1)), `doubleBetween`, `bool(chance)`, `gaussian(mean, deviation)` (Box-Muller), `bytes(count)`, `pick(items)` (null when empty), `shuffled(items)` (Fisher-Yates) and `sample(items, count)`. `Random()` draws its seed from the system's secure source without linking `crypto`, or under `test.random(seed)` from the test's sequence (19.7), and `startSeed` gives the seed back so a run can be repeated. It is not for secrets: `crypto.random` is. Tested by `run/math_random.dovy` against the reference algorithm, in every build and the reference interpreter. Not yet: `list.shuffled()` with the prelude's own generator, and other distributions (exponential, Poisson).
- The usual functions are methods of the float types in the prelude, so they need no import: `exp`, `exp2`, `expm1`, `log` (natural), `log2`, `log10`, `log1p`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `sinh`, `cosh`, `tanh`, `asinh`, `acosh`, `atanh`, `cbrt`, `sqrt`, `floor`, `ceil`, `round` (halves away from zero), `trunc`, `abs`, `pow(exponent)` (also `x ** y`), `atan2(x)` (`y.atan2(x)`, the angle of the point `(x, y)`) and `hypot(other)`, `gamma()`, `lnGamma()` (the logarithm of `|gamma()|`), `erf()` and `erfc()`, with the getters `isNaN`, `isInfinite` and `isFinite`. They are the C math library's functions, declared once in the prelude (`@Foreign`), so a program that declares one of them itself shares the same C function, and they give the same results compiled, in the reference interpreter and at compile time (`const HALF_PI = 1.0.atan2(0.0)`), where the compiler calls the same library. `math` provides the constants (`PI`, `TAU`, `E`, `SQRT2`, `LN2`, `LN10`) and the aliases `π` and `τ`.
- Status: `x.sqrt()` is one instruction on every target, on `f64`, `f32`, `f16` and `bf16`: correctly rounded, NaN for a negative number, a half computed in `f32` and rounded once. The other functions, `**` on floats and `math`'s constants are implemented on `f64` and `f32`, and on `f16` and `bf16` computed in `f32` and rounded once (`run/float_math.dovy`); every float type implements `Pow`, so `a ** b` in generic code bounded by `Pow` calls `pow` (`run/generic_pow.dovy`).
- `Float` follows IEEE 754. `NaN` is not equal to itself; `x.isNaN` tests for it. The comparison operators follow IEEE 754 in direct and in generic code alike, and sorting uses the IEEE total order, so a list with NaNs still sorts; the full rules are in [25.9](25-semantics.md#259-floating-point).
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

**Status:** the benchmark suite has an `autovec` suite of plain loops against the same loops in C (27.2). A loop that uses a list variable only through `get`, `set` and `count` makes the list unique and reads its count once, before the loop, so each `y[i] = ...` is a checked store and `saxpy` (`y[i] = a * x[i] + y[i]`) runs at 1.02x its C reference, down from 3.4x (`run/list_in_place.dovy`). A loop whose whole body is `sum += x` over a list of `Int` keeps its overflow check exact and still vectorizes: it runs by blocks of 2^12 elements, each summed with wrapping additions while checking that every element is below 2^50 in size; when they are and the sum before the block is below 2^62, no running sum can overflow, and otherwise the block runs again with checked additions and fails at the same element (`run/int_sum_blocks.dovy`). `int-sum` went from 1.61x to 1.15x; the rest is the cost of that check against a C loop that has none. The same blocks compute the other sums of integers (`run/sum_blocks.dovy`, each against the same sum one checked step at a time): a sum into an `Int` or an `i32` variable of a term made of the element, a wider integer made of it (`Int(x)`), literals, `+`, `-` and `*`; the same sum written as a chain, `xs.sum()`, `xs.sumOf { it * it }` or after `map` stages; and a sum over a range of indices, `for i in a..<b { sum += xs[i] * ys[i] }`, of elements of up to four lists held in variables. How small the elements must be for a block's wrapped sum to be exact follows from the term, by interval arithmetic at compile time: below 2^50 in size for `sum += x`, below 2^24 for `sum += x * x`, and no test at all when the element's type is narrow enough (`sum += Int(x)` over a `List<i32>`, or over a `List<u8>` times a constant). A block of a range also runs the checked way when one of its indices is outside one of the lists, so an index out of range fails where it did. `countWhere` adds without a check, since a count cannot pass the list's length. On a processor with AVX-512, a dot product of two `List<Int>`, a sum of squares and a widening sum of `i32` together went from 0.44 s to 0.19 s (C with wrapping arithmetic and `-march=native`: 0.14 s), and at the baseline from 0.44 s to 0.38 s (C: 0.30 s), where the 64-bit multiply has no vector instruction. Sums with a condition (`if`), sums of floats, which must be added in order, and products still take one step at a time; a maximum, a minimum and the bitwise reductions have no check and were vectorized already.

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

`Tensor<T>` is part of 1.0. It is a value type with copy-on-write storage, strided views, broadcasting and the operators above, and it lives on a device: the CPU or a GPU.

```kotlin dovy
import tensor.{Tensor}
import gpu.{Device}

let gpu = Device.best()?
let x = Tensor.randn([64, 784], on = gpu)
let w = Tensor.randn([784, 10], on = gpu)
let y = (x @ w).softmax(axis = 1)                // vendor matmul, then one fused kernel
```

- Chains of element-wise operations and reductions are fused into one loop or one GPU kernel, with no temporaries.
- `RaggedTensor<T>` holds a batch of rows of different lengths (sequences, token lists, variable-size samples) as one buffer and one list of row offsets, without padding. Element-wise operations, reductions per row, matrix products against a dense tensor and attention accept it directly, and `ragged.padded(to = n)` and `Tensor.ragged(rows)` convert.
- Matrix products, convolutions and attention call the fastest library for the device: an optimized BLAS on the CPU, cuBLAS and cuDNN, rocBLAS and MIOpen, Metal Performance Shaders, oneDNN.
- Tensors share memory with NumPy and PyTorch through the buffer protocol and DLPack, on the CPU and the GPU.

Details are in [27.6](27-performance.md#276-tensors).

**Status:** the `tensor` package (`std/tensor`) has `Tensor<T>` for `f32`, `f64`, `Int`, `f16` and `bf16` on the CPU (the 16-bit types compute element-wise in their own precision, and accumulate `sum`, `mean` and `@` in `f32` with one rounding at the end, as PyTorch does on the CPU; `toF32`, `toF64`, `toF16` and `toBf16` convert, ties to even): row-major storage shared copy-on-write, views that copy nothing (`t`, `transposed`, `slice`, `row`, `reshaped` of contiguous data), `rows` gathering rows by index, values safe to share between fibers (an `async` block can take a tensor), `f16` and `bfloat16` rounding as NumPy and PyTorch round (`floatToHalf`, `floatToBf16`, `roundedToHalf`, `roundedToBf16`), `.npy` files read and written (`loadNpy`, `saveNpy`, `decodeNpy`, `encodeNpy`, and `openNpy` reading rows on demand: float, integer and boolean dtypes of NumPy's versions 1 to 3, either byte order, C or Fortran order), NumPy's broadcasting for `+ - * /` (with a scalar on the right too) and `zip`, `map`, `exp`, `log`, `tanh`, `sqrt`, `relu`, `softmax`, `sum`, `mean`, `max` and `min` of everything or along an axis (`keep` leaves it with size 1), `argmax`, and `@` for vectors, matrices and stacks of matrices whose leading dimensions broadcast. Contiguous element-wise work, sums and the matrix product (i-k-j order) run on `Simd<T, 8>`; a 512 x 512 `f32` product takes about 40 ms on one core. Tensors are made by the package's functions (`tensor`, `vector`, `matrix`, `scalar`, `full`, `zeros`, `ones`, `arange`, `eye`, `randn` and `uniform` with a seed that gives the same values everywhere), which know the element type and give each tensor its `Kind`; they become `Tensor.zeros(...)` once compile-time reflection is compiled inside generic types. `RaggedTensor<T>` is in `std/tensor/ragged.dovy` (built with `ragged(rows)`; `Tensor.ragged` waits for static members of generic types). Not yet: devices and GPUs, fusion, indexing with `[]`, element-wise comparisons and masks, BLAS for large products, and sharing memory with NumPy and PyTorch (a tensor reaches NumPy as nested lists, or through `python.view` of `toList()`).

## 14.8 Shapes in types *(research)*

```kotlin dovy
fun forward(x: Tensor<f32, [B, 784]>, w: Tensor<f32, [784, 10]>): Tensor<f32, [B, 10]> = x @ w
```

With shapes as compile-time parameters, a mismatched matrix product is a compile error instead of a failure an hour into training. The design is open; it must not make simple code harder to write. Until it is settled, shapes are checked at run time when a tensor operation starts, and the compiler checks them already wherever they are constants.

## 14.9 GPU kernels and automatic differentiation

Both are part of 1.0.

- **GPU kernels.** A function marked `@Kernel` is written in ordinary Dovy and compiled for CUDA, ROCm, Metal, Vulkan and WebGPU by the same compiler. Existing GPU libraries are bound through the C interop and their device buffers are used directly. See [27.7](27-performance.md#277-gpu-programming).
- **Automatic differentiation.** `@Differentiable` on a function makes the compiler generate its derivative as a source transformation, optimized with the rest of the code. `grad`, `valueAndGrad`, `vjp` and `jvp` are in `math.diff`, and the `ml` package provides layers, optimizers and training on top. See [27.8](27-performance.md#278-automatic-differentiation).

**Status:** a first `ml` package (`std/ml`) trains small networks on the CPU over `Tensor<f32>`: `Linear` (He initialization from a seed), `ReLU`, `Tanh` and `Sequential` behind a `Layer` trait, `mse`, `crossEntropy` (softmax of the logits) and `binaryCrossEntropy` (from logits, stable for large ones) returning the loss with the gradient of the prediction, and the `SGD` (with momentum) and `Adam` optimizers over `Parameter`s. `Embedding`, `LayerNorm` and `Dropout` (with `train(false)` for evaluation) are there too, `Linear` keeps PyTorch's `[outputs, inputs]` weight layout, and layers name their parameters as PyTorch does (`0.weight`), so `save` and `load` write and read checkpoints in the safetensors format that PyTorch and Hugging Face exchange (`loadTensors` reads `F32`, `F16`, `BF16` and `F64` as `f32`). `Batches` cuts a dataset into shuffled batches, the same from a seed, and `Batches.each(prefetch)` gathers the next batches on a fiber while the body trains. `FileBatches` trains from `.npy` files larger than memory, reading contiguous batches on a fiber, in an order shuffled per epoch. `Conv2d` (stride, padding; im2col onto the matrix product), `BatchNorm2d` (running statistics kept as buffers, `running_mean` and `running_var`, saved with the parameters), `MaxPool2d`, `AvgPool2d`, `GlobalAvgPool` and `Flatten` work on `[batch, channels, height, width]` as in PyTorch, and `MultiHeadAttention` (optionally causal) on `[batch, positions, size]`; `Linear` takes any number of leading batch axes. A decoder-only transformer is built from `Embedding`, `PositionalEmbedding`, `Residual`, `LayerNorm`, `MultiHeadAttention`, `GELU` (the tanh form) and `Linear`, and trained with `Adam`'s `weightDecay` (AdamW), `clipGradients` and `cosineRate` (warm-up, then cosine decay; optimizers' `rate` can change between steps). For several tasks over shared layers, `gradients(model, grad)` takes one task's gradients from the values kept by one forward pass without touching the parameters' own, and `projectConflicts` applies PCGrad's gradient surgery before summing them. For mixed precision, checkpoints can be written as `F16` or `BF16` (`save(model, path, dtype = "BF16")`), and `LossScaler` scales the loss's gradient and unscales the parameters' gradients, skipping a step and halving the scale on overflow, as PyTorch's `GradScaler` does; and `model.autocast(Precision.Bf16)` (or `F16`) runs the matrix products of `Linear`, `Conv2d` and `MultiHeadAttention`, forward and backward, on operands rounded to the 16-bit type, accumulating in `f32` and rounding the result once (`ml.product(a, b, precision)`), as PyTorch's autocast does on tensor cores, while parameters, gradients and the other operations stay `f32` (`run/ml_autocast.dovy` checks the rounding and trains one network in each precision). Training is data-parallel over the machine's cores with `dataParallel(make, loss, workers) { dp -> ... }`: each worker task builds its own copy of the model with `make` (a layer keeps what its backward pass needs, so copies are never shared), `dp.step(x, y)` splits the batch by rows over the workers, sends them the main copy's parameter values, and adds their gradients to the main copy's weighted by their share of the rows, in worker order, so the result is the whole batch's gradient and the same on every run; an optimizer over `dp.model.parameters()` then steps as usual. Across the machines of a cluster (29.10), training goes over remote tasks: `shipParameters(model)` and `shipRows(x, from, to)` pack tensors as `Shipment`s (a shape and its values), a remote task runs `workerStep(makeModel(), values, xs, ys, loss)` on each worker node, which builds the model there and ships back its loss and gradients, and `gather(model, results)` adds them to the main copy weighted by rows in worker order, so the result matches one model trained on the whole batch (`run/ml_distributed.dovy` trains over a simulated three-node cluster). Until `@Differentiable` is compiled, each layer writes its own backward pass: `forward` keeps what `backward` reads, and `backward` adds its parameters' gradients and returns its input's, so the compiled derivatives of 27.8 replace them later behind the same layers (`run/ml_xor.dovy` learns XOR with each loss; `run/ml_layers.dovy` checks the backward passes against finite differences and round-trips checkpoints; `run/ml_conv_attention.dovy` checks convolutions and attention the same way, then trains a small convolutional classifier and a small causal language model; `run/ml_transformer.dovy` trains a two-block transformer; `run/ml_tasks.dovy` trains two heads with surgery; `run/ml_mixed.dovy` checks rounding, half-size checkpoints and loss scaling; `run/ml_files.dovy` trains from files; `run/ml_norm.dovy` checks the normalization and pooling layers; `run/ml_parallel.dovy` checks that data-parallel training gives one model's losses). Not yet: `@Differentiable` and `math.diff`, half-precision storage of activations, fast convolution and attention kernels.

PyTorch and other frameworks remain usable through 14.6, for existing models and checkpoints; they are not required to train or serve a model.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
