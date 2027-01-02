# GPU

Kernels for the GPU written in Dovy, compiled by the same compiler for CUDA and Metal first, then ROCm, Vulkan and WebGPU, with Dovy's own matrix-product, attention and normalization kernels fused with what surrounds them.

> **Where it stands.** The `gpu` package and `@Kernel` are built, in both compilers. Kernels run on Apple GPUs through Metal today, and a multimodal model trains there: see the [GENTA benchmark](https://dovy.cc/genta.html) against PyTorch. For CUDA the kernels compile to PTX and pass NVIDIA's assembler, but they have not been run on NVIDIA hardware yet. ROCm, Vulkan and WebGPU come after.

## A kernel

```kotlin dovy preview
import gpu.{Device, GpuSlice, Thread}

@Kernel
fun saxpy(thread: Thread, a: f32, x: GpuSlice<f32>, y: GpuSlice<f32>) {
    let i = thread.global.x
    if i < x.count { y[i] = a * x[i] + y[i] }
}

fun main(): Result<Unit> {
    let dev = Device.best()?                         // a GPU when there is one, else the CPU
    let x = dev.upload(xs)?
    let y = dev.upload(ys)?
    launchSaxpy(2.0, x.slice, y.slice, on = dev, threads = xs.count, block = 256)?
    print(y.download()?.take(4))
    return Ok(())
}
```

## How it is built

- **One kernel language, every vendor.** A `@Kernel` function is compiled to PTX for CUDA, AMDGPU code for ROCm and SPIR-V for Vulkan (for CUDA and ROCm through MLIR with `DOVY_KERNELS=mlir`); for Metal and WebGPU, the SPIR-V is translated to Metal Shading Language and WGSL at build time. The kernel is embedded in the binary for every enabled backend, and `Device.best()` chooses at run time.
- **No hidden slow path.** A kernel may use value types, `Simd`, `Array`, the mathematical functions of `f32` and `f64`, `GpuSlice` and shared memory; allocation, class references, fibers and I/O are compile errors inside it.
- **Control.** Thread, block and grid indices, `gpu.sync()`, atomics, warp and subgroup operations, tensor-core matrix operations where the device has them, streams.
- **Launch graphs.** `dev.capture { step(batch) }` records a training step's kernels, copies and collectives once, and `graph.replay(...)` runs them again with one call, through CUDA graphs or Metal indirect command buffers.
- **Vendor libraries where they are faster.** cuBLAS, cuDNN and Metal Performance Shaders are bound and used where they beat Dovy's own kernels; NCCL for collectives across GPUs.

## Targets

| Measure | Target |
|---|---|
| A `@Kernel` against the same kernel hand-written in CUDA C++ or Metal Shading Language | Within 1.15 times |
| Step time on the reference models | At least equal to the leading eager frameworks on the same GPU |
| Peak memory of a training step | At most 70% of the leading eager frameworks, without checkpointing |

## Choosing code for the device

`dev.backend` names the device's kind, `dev.has(Feature.TensorCores)` (also `Fp8`, `Bf16`, `Tma`, `UnifiedMemory`, `SubgroupMatrix`) asks what it has, and `dev.cuda?.computeCapability` gives a CUDA GPU's capability (`sm_90`), `null` elsewhere. An operation with implementations per device is a `gpu.Op`: declared with its reference implementation, then given implementations per backend and per minimum capability; each call runs the most specific one the device has, and `verify` checks each against the reference.

```kotlin dovy
import gpu.{Device, Backend, Capability, Op}

fun twice(x: f64): f64 = x * 2.0

fun main() {
    let op = Op<f64, f64>("twice", twice)
    op.impl(Backend.Cuda, { x -> x + x }, minCapability = Capability(9, 0), name = "hopper")
    let hopper = Device.planned(Backend.Cuda, Capability(9, 0))
    print("${op.chosen(Device.cpu())} ${op.chosen(hopper)}")
    print(op.call(21.0, on = Device.cpu()))
}
```

```text
reference hopper
42
```

`Device.planned` makes a device that answers but runs nothing, to test the choice on a machine without it.

## Kernels from a vendor's tools

`dev.load(path)` takes a file of kernels written in the vendor's own language: a `.metal` source or a `.metallib` on Metal, a `.ptx`, `.cubin` or `.fatbin` on CUDA, a `.hsaco` on ROCm. A kernel is launched by its name, on the same buffers as Dovy's:

```kotlin dovy
import gpu.{Args, Device, GpuError}

fun main(): Result<Unit, GpuError> {
    let dev = Device.openMetal()?
    let x = dev.upload<f32>([1.0, 2.0, 3.0, 4.0])?
    let kernels = dev.load("kernels/scale.metal")?
    use args = Args()
    args.value(f32(0.5))                         // a scalar
    args.buffer(x.slice)                         // the address of a buffer
    kernels.launch("scale", args, blocks = 1, block = 4)?
    print(x.download()?)
    Ok(Unit)
}
```

The arguments are bound in the order the kernel declares them. Nothing checks them against the kernel, and nothing keeps it within its buffers: a `@Kernel` does both.

### Built with the program

Sources in a vendor's language can also be compiled with the program. List them in `dovy.toml`:

```toml
[gpu]
sources = ["kernels/axpy.cu", "kernels/axpy.hip", "kernels/axpy.metal"]
```

and load the one for the device by the package's name and the file's: `dev.built("shop.axpy")?.launch("axpy", args, blocks = 16, block = 256)?`. `.cu` files go through `nvcc`, or `clang` where it is not installed; `.hip` files through `clang`; a `.metal` file is compiled on the Mac that runs it. An error in a source stops the build. Without a compiler for a file the program still builds, and `built` gives an `Err` that says what was missing. The [specification](../../spec/27-performance.md) lists the other keys.

## Mathematical functions in kernels

A kernel calls the mathematical functions of `f32` and `f64` as any code does: `exp`, `log`, `tanh`, `pow`, `erf`, `atan2`, `floor` and the others the C library has, but `gamma` and `lnGamma`. On CUDA they are the compiler's own, written in plain arithmetic (a GPU has no C library), within 4 ulp of the C library for `f64` (16 for `pow`) and 2 ulp for `f32`; only those a kernel calls go into its code. On Metal they are its `precise` functions. The CPU fallback calls the C library, so it gives the same numbers as the same code run as a loop.

```kotlin dovy
import gpu.{Device, GpuSlice, Thread}

@Kernel
fun gelu(thread: Thread, xs: GpuSlice<f32>, ys: GpuSlice<f32>) {
    let i = thread.global.x
    let x = xs[i]
    ys[i] = 0.5 * x * (1.0 + (x / f32(2.0).sqrt()).erf())
}

fun main(): Result<Unit> {
    let dev = Device.cpu()
    let input: List<f32> = [-1.0, 0.0, 1.0, 2.0]
    let xs = dev.upload(input)?
    let ys = dev.allocate<f32>(4)?
    launchGelu(xs.slice, ys.slice, on = dev, threads = 4)?
    print(ys.download()?)
    Ok(Unit)
}
```

```text
[-0.15865526, 0, 0.8413447, 1.9544997]
```

A call of another C function inside a kernel is a compile error that names it.

## The package's own kernels

The `gpu` package has its own kernels, written in Dovy with shared memory, for row-major `f32` matrices in `GpuSlice`s: `matmul(a, b, c, m, k, n, on = device)` computes `c = a @ b` with tiles of 16 by 16 (the sums of the plain loop, in its order), `softmaxRows(x, y, rows, cols, on = device)` and `layerNormRows(x, gamma, beta, y, rows, cols, eps, on = device)` work a block per row. Each returns `Result<Unit, GpuError>` and refuses slices shorter than the sizes given.

```kotlin dovy
import gpu.{Device, matmul, softmaxRows}

fun main(): Result<Unit> {
    let dev = Device.cpu()
    let av: List<f32> = [1, 2, 3, 4, 5, 6]
    let bv: List<f32> = [1, 0, 0, 1, 1, 1]
    let a = dev.upload(av)?
    let b = dev.upload(bv)?
    let c = dev.allocate<f32>(4)?
    matmul(a.slice, b.slice, c.slice, 2, 3, 2, on = dev)?
    print(c.download()?)
    let p = dev.allocate<f32>(4)?
    softmaxRows(c.slice, p.slice, 2, 2, on = dev)?
    print(p.download()?)
    Ok(Unit)
}
```

```text
[4, 5, 10, 11]
[0.26894143, 0.7310586, 0.26894143, 0.7310586]
```

### Attention

`attention(q, k, v, out, lse, batchHeads, seqQ, seqK, dim, causal, on = device)` is fused scaled-dot-product attention: for each head, `out = softmax(q kᵀ / sqrt(dim)) v`, the heads one after the other in each slice and head sizes up to 128. It never keeps the matrix of scores: the keys and values go through shared memory 16 at a time and the softmax is computed as they come. `lse` gets each query's log-sum-exp, which `attentionBackward(q, k, v, out, lse, dOut, dq, dk, dv, batchHeads, seqQ, seqK, dim, causal, on = device)` reads to give the gradients of `q`, `k` and `v` from `dOut`, the gradient of `out`. With `causal`, query `i` sees the keys up to `i + seqK - seqQ`.

```kotlin dovy
import gpu.{Device, attention}

fun main(): Result<Unit> {
    let dev = Device.cpu()
    let qv: List<f32> = [1, 0, 0, 1]
    let kv: List<f32> = [1, 0, 0, 1]
    let vv: List<f32> = [10, 0, 0, 20]
    let q = dev.upload(qv)?
    let k = dev.upload(kv)?
    let v = dev.upload(vv)?
    let out = dev.allocate<f32>(4)?
    let lse = dev.allocate<f32>(2)?
    attention(q.slice, k.slice, v.slice, out.slice, lse.slice, 1, 2, 2, 2, true, on = dev)?
    print(out.download()?)
    Ok(Unit)
}
```

```text
[10, 0, 3.3023844, 13.395231]
```

## Shared memory and barriers

The threads of a block share memory: `thread.shared<T>(n)` is a `GpuSlice` of `n` elements that every thread of the block sees, and `thread.sync()` waits until every thread of the block has reached it. On CUDA the array is in shared memory and `sync` a barrier; on Metal they are `threadgroup` memory and `threadgroup_barrier`. On the CPU a kernel that syncs runs each block's threads together, so the same code gives the same result there. Call `sync` and `shared` in the kernel's own body, and launch a multiple of the block size.

```kotlin dovy
import gpu.{Device, GpuSlice, Thread}

@Kernel
fun reverseEach4(thread: Thread, xs: GpuSlice<Int>, out: GpuSlice<Int>) {
    let tile = thread.shared<Int>(4)
    let t = thread.local.x
    tile[t] = xs[thread.global.x]
    thread.sync()
    out[thread.global.x] = tile[3 - t]
}

fun main(): Result<Unit> {
    let dev = Device.cpu()
    let input: List<Int> = [1, 2, 3, 4, 5, 6, 7, 8]
    let xs = dev.upload(input)?
    let out = dev.allocate<Int>(8)?
    launchReverseEach4(xs.slice, out.slice, on = dev, threads = 8, block = 4)?
    print(out.download()?)
    Ok(Unit)
}
```

```text
[4, 3, 2, 1, 8, 7, 6, 5]
```

## Variants and operations, declared

The same choices can be written on the functions themselves. `@Kernel(variantOf = "scale", on = "Cuda", minCapability = "sm_90")` makes a kernel the code of another kernel of the file for one backend, from one capability on: it takes the same parameters, has no launcher of its own, and the other kernel's launcher runs it on such a device (the most specific variant first, the kernel itself elsewhere; a variant `on = "Cpu"` replaces it on the CPU). `@Op` makes a function the reference of an operation; `@OpImpl(of = "name", on = "Cuda")` registers an implementation with the same parameters and result, and `@OpGrad(of = "name")` its derivative, taking the parameters and the cotangent of the result. The compiler declares `nameOn(..., on = dev)`, which runs the most specific implementation the device has, and `nameOp()`, the operation as a `gpu.Op` for `chosen`, `verify` and `backward`.

A function that uses one backend's own instructions is marked `@BackendOnly(on = "Cuda")`: calling it from anything but a variant, an implementation or another such function of that backend is a compile error, so portable code cannot reach a CUDA instruction by accident. The packages `gpu.cuda`, `gpu.rocm`, `gpu.metal`, `gpu.vulkan` and `gpu.webgpu` are made of such functions: what the threads of a warp, a wave, a SIMD group or a subgroup can read of each other without shared memory, such as `cuda.shuffle(x, lane)`, `rocm.readLane(x, lane)`, `metal.sum(x)` or `vulkan.any(found)` ([the whole list](../../spec/27-performance.md#backend-specific-operations)).

```kotlin dovy
import gpu.{Device, Backend, Capability}

@Op
fun twice(x: f64): f64 = x * 2.0

@BackendOnly(on = "Cuda")
fun fusedAdd(x: f64): f64 = x + x

@OpImpl(of = "twice", on = "Cuda", minCapability = "sm_90")
fun twiceHopper(x: f64): f64 = fusedAdd(x)

fun main() {
    let hopper = Device.planned(Backend.Cuda, Capability(9, 0))
    print("${twiceOp().chosen(Device.cpu())} ${twiceOp().chosen(hopper)}")
    print(twiceOn(21.0, on = Device.cpu()))
}
```

```text
reference twiceHopper
42
```

Under `dovy test --device cuda,metal,cpu` each launch of a kernel with variants runs the portable kernel and then every variant the device can run, on the same contents, and gives an `Err` when one differs, naming the element. Floating-point numbers may be off by a thousandth; `dev.compareVariants(within = 1e-5)` in a program asks for the same with another tolerance.

## Order of work

1. The MLIR backend for tensors, with fusion and CPU kernels: in progress.
2. `@Kernel` for CUDA and Metal; matrix-product, attention and normalization kernels: done.
3. The reference models trained on CUDA and Metal and benchmarked against PyTorch: measured on Metal; CUDA waits for NVIDIA hardware.


---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
