# Training

How to feed a model and run its training loop well: batches loaded on fibers, learning-rate schedules, gradient clipping and mixed precision. All of it works on the CPU; training also runs on Apple GPUs through Metal, mixed precision included.

## Loading data

`Batches` cuts a dataset into shuffled batches, the same from a seed. `each(prefetch = n)` gathers the next batches on a fiber while the body trains on the current one, so reading and decoding overlap the arithmetic. `FileBatches` trains from `.npy` files larger than memory, reading contiguous batches on a fiber, in an order shuffled per epoch. Because tensors cross fibers like other values, products can also run on other fibers:

```kotlin dovy
import tensor.{Tensor, arange, randn}
import ml.{Sequential, Linear, Tanh, Adam, Batches, mse}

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

## Schedules and clipping

```kotlin dovy
let adam = Adam(net.parameters(), rate = f32(0.001), weightDecay = f32(0.01))
for step in 0..<total {
    adam.rate = cosineRate(step, total, f32(0.001), warmup = 100)
    let loss = crossEntropy(net.forward(x), labels)
    net.backwardParameters(loss.grad)
    clipGradients(net.parameters(), maxNorm = f32(1.0))
    adam.step()
}
```

`backwardParameters` is `backward` without the gradient of the model's input, which a training step never uses: a first `Linear` or `Conv2d` layer skips the matrix product that computes it, as PyTorch skips the gradient of a tensor that does not require one.

## Mixed precision

`layer.autocast(Precision.Bf16)` (or `F16`) runs a layer's matrix products on operands rounded to half precision, accumulates in `f32` and rounds the result once, while parameters and gradients stay `f32`. A `LossScaler` keeps small `f16` gradients from flushing to zero. Attention and convolution compute their products in half precision too:

```kotlin dovy
import tensor.{Tensor, randn}
import ml.{Sequential, Linear, ReLU, MultiHeadAttention, Conv2d, Adam, Precision, product, mse}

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


### On a device

On a GPU the switch is the device's: `dev.useMixedPrecision()` makes what supports it read its inputs as `bf16` and sum in `f32`, with tensors, weights, gradients and the optimizer's state left in `f32`. Today that is the convolutions on the matrix hardware of an Apple M5's cores, forward and backward, about twice as fast there, within 1% of `f32`, and the large matrix products on that hardware, which read `bf16` copies of their inputs and take 0.35 to 0.5 of the time; small ones stay in `f32`, where the copies would cost more than they save. `bf16` has the range of `f32`, so no `LossScaler` is needed. `gpu.tensor.mixedRefusal(dev)` says why it does not run where it does not.

`dev.useMixedPrecision(kept = true)` saves memory too, on every backend: the layers of a model made by `onDevice` keep what their backward pass reads in `bf16`, two numbers to a word, and turn it back to `f32` when they read it. Parameters, gradients and the optimizer's state stay in `f32`, and the gradients change by less than 1%. A transformer of six blocks of width 64 takes 27% less memory for a step, all counted; the larger the batch, the closer the part kept comes to half. Each tensor kept costs a copy on the way forward and one on the way back. A layer of your own does the same through the `keeper` of its `DeviceBuilder`: `keeper.keep(x)` in `forward`, `.get()` in `backward`.

```kotlin dovy
import gpu.{Device}
import gpu.tensor.{mixedRefusal}

fun main(): Result<Unit> {
    let dev = Device.best()?
    dev.useMixedPrecision()
    print(dev.mixedPrecision)                    // true
    print(mixedRefusal(dev))                     // why not, "" where it runs
    Ok(Unit)
}
```

## On several GPUs

`Device.all()` lists the machine's GPUs, and `replicasOn` puts a replica of the model on each device it is given, with an optimizer of its own. A step gives each replica its rows of the batch, averages the gradients across the devices and moves them all alike, so they hold the same parameters bit for bit and the training is the one a single device makes on the whole batch. On NVIDIA and AMD GPUs the sum goes through NCCL or RCCL where it is installed, and through copies between the GPUs elsewhere; `team.through` says which.

```kotlin dovy
import gpu.{Device}
import gpu.tensor.{DeviceIds, crossEntropy}
import ml.{Linear, ReLU, Sequential}
import ml.device.{DeviceAdam, replicasOn}
import tensor.{Tensor, randn}

fun main(): Result<Unit> {
    let model = Sequential([Linear(8, 32, seed = 1), ReLU(), Linear(32, 3, seed = 2)])
    let gpus = Device.all()
    // Without a GPU, two devices on the CPU show the same thing.
    let devices = if gpus.isEmpty { [Device.cpu(), Device.cpu()] } else { gpus.map { it.open()? } }
    let team = replicasOn(model, devices) { ps -> DeviceAdam(ps, rate = 0.01) }?

    let x: Tensor<f32> = randn([64, 8], seed = 3)
    let labels = List.generate(64) { i -> i % 3 }
    for _ in 0..<5 {
        let _ = team.step(labels.count) { r ->
            let made = crossEntropy(r.net.forwardFrom(r.share(x)), DeviceIds(r.shareOf(labels), [r.rows], r.net.device))
            r.net.backwardParameters(made.grad)
            made.value
        }?
    }
    print(team.agree())                          // true: every replica, bit for bit
    team.pull()                                  // the trained parameters, back in `model`
    Ok(Unit)
}
```

## Pitfalls

- **Seed every random tensor**, so a run can be repeated exactly.
- **Watch the learning rate before the model.** A loss that becomes `NaN` within a few steps nearly always means the steps are too large.
- **`f16` overflows past 65504.** Keep parameters, gradients and losses in `f32` and let autocast round the operands only; prefer `bf16` when values range widely, and `f16` with a `LossScaler`.

The complete programs on this page are also in the [AI and numerical computing guide](../../docs/13-ai-and-numbers.md), where the compiler's test suite runs them and checks their output.

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
