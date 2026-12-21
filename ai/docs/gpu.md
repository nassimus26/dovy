# GPU

Kernels for the GPU written in Dovy, compiled by the same compiler for CUDA and Metal first, then ROCm, Vulkan and WebGPU, with Dovy's own matrix-product, attention and normalization kernels fused with what surrounds them.

> **Planned.** The `gpu` package and `@Kernel` are specified (chapters 14.9 and 27.7 of the specification) and not built yet. Dovy-AI trains on the CPU today. The examples below show the design.

## A kernel

```kotlin dovy preview
import gpu.*

@Kernel
fun saxpy(a: f32, x: GpuSlice<f32>, y: inout GpuSlice<f32>) {
    let i = thread.global.x
    if i < x.count { y[i] = a * x[i] + y[i] }
}

fun main(): Result<Unit> {
    let dev = Device.best()?                         // CUDA, ROCm, Metal, Vulkan or WebGPU
    let x = dev.upload(xs)?
    var y = dev.upload(ys)?
    saxpy.launch(on = dev, threads = xs.count)(2.0, x, &y)?
    print(y.download()?.take(4))
    Ok(())
}
```

## How it is built

- **One kernel language, every vendor.** A `@Kernel` function is compiled through MLIR, to PTX for CUDA, AMDGPU code for ROCm and SPIR-V for Vulkan; for Metal and WebGPU, the SPIR-V is translated to Metal Shading Language and WGSL at build time. The kernel is embedded in the binary for every enabled backend, and `Device.best()` chooses at run time.
- **No hidden slow path.** A kernel may use value types, `Simd`, `Array`, `math` functions, `GpuSlice` and shared memory; allocation, class references, fibers and I/O are compile errors inside it.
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

## Order of work

1. The MLIR backend for tensors, with fusion and CPU kernels.
2. `@Kernel` for CUDA and Metal; matrix-product, attention and normalization kernels.
3. The reference models trained on CUDA and Metal and benchmarked against PyTorch.


---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
