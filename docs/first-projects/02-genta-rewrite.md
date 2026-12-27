# First project: genta in Dovy

[Back to the first projects](README.md)

genta is an advanced multi-task PyTorch project. The goal of rewriting it in Dovy is to make it **run faster**: faster training steps, faster data loading, faster inference, with the same results. Like the [database](01-sharded-database.md), it starts **once the compiler is ready** ([readiness gates](README.md#when-each-project-starts)) and does not change the order of the [roadmap](../../spec/roadmap.md).

This design is written from that description alone. genta's source has not been read yet; section 7 lists what to inventory when it is, and the plan below holds for any multi-task PyTorch project of that kind.

## 1. Why this project

The database tests Dovy's systems half; genta tests its AI half, and gives a measured before-and-after on a real codebase rather than a benchmark written for the occasion. It exercises [chapter 14](../../spec/14-numerics-and-ai.md), the tensor, GPU and differentiation sections of [chapter 27](../../spec/27-performance.md), the MLIR backend of [21.8](../../spec/21-implementation.md), Python interop and migration ([15.3](../../spec/15-interop.md#153-python), [16](../../spec/16-migration.md)), and training across machines ([29.10](../../spec/29-distributed-execution.md#tensors-and-training-on-many-machines)).

## 2. Where a multi-task PyTorch project loses time

Speed comes from removing these costs, so the plan is organized around them.

| Cost | Why it happens in PyTorch | What removes it in Dovy |
|---|---|---|
| Data loading and augmentation | Python worker processes, pickling between them, the interpreter lock | Native code on fibers across every core, zero-copy batches into tensors ([11](../../spec/11-concurrency.md), [28.7](../../spec/28-collections-and-streams.md#287-concurrent-stages)) |
| Per-step Python overhead | Each step runs thousands of Python-level operations: per-task heads, losses, weighting, metrics, logging | Compiled host code; the step is one native function |
| Many small kernels | Each task head and loss is several small kernels; launch overhead dominates | Fusion at compile time through MLIR, horizontal fusion of independent task heads, captured launch graphs (gap [G9](README.md#g9-horizontal-fusion-and-captured-launches)) |
| Host and device synchronization | `.item()`, metrics and dynamic Python control flow force syncs | Metrics accumulated on the device; control flow compiled, not traced |
| Graph breaks in `torch.compile` | Dynamic control flow per task, data-dependent shapes | Dovy compiles the whole program ahead of time, control flow included, with symbolic shapes in the `dovy.tensor` dialect ([21.8](../../spec/21-implementation.md)) |
| Gradient bookkeeping for multi-task methods | Per-task backward passes over the shared trunk, done in Python | Reverse-mode differentiation as a compiled source transformation ([27.8](../../spec/27-performance.md#278-automatic-differentiation)) |
| Distributed training overhead | Python-driven bucketing and communication scheduling | Collectives inserted by the compiler from the sharding of operands, over NCCL ([29.10](../../spec/29-distributed-execution.md#tensors-and-training-on-many-machines)) |

## 3. The plan: three stages

The port is incremental: at every stage genta runs, trains and produces the same results, and each stage moves more of it into Dovy.

### Stage 1. Dovy around PyTorch (after Phase 3)

Dovy becomes the host program; models stay in PyTorch through `import py` ([14.6](../../spec/14-numerics-and-ai.md#146-using-numpy-and-pytorch)).

- The **data pipeline** is rewritten in Dovy: reading, decoding, augmentation, tokenization, per-task sampling and batching, on fibers, with batches handed to PyTorch through DLPack without a copy.
- The **training loop, task scheduler, loss weighting, metrics, logging and checkpoint management** move to Dovy; the forward and backward passes still call PyTorch.
- The interpreter lock is taken only around calls into Python, on a dedicated thread ([15.3](../../spec/15-interop.md#the-interpreter-lock)); with free-threaded Python, calls run in parallel.
- **Expected gain:** all of the data-loading cost and most of the per-step host overhead. It needs Python interop (Phase 3, step 8), so this stage is the earliest useful one.

### Stage 2. Native inference and kernels (Phase 5)

- `dovy migrate` from Python (Phase 5) translates genta's non-model code that Stage 1 did not rewrite by hand.
- Models are rewritten with native `Tensor` and loaded from PyTorch checkpoints converted to safetensors. **Inference runs natively**, fused by the MLIR backend, with vendor libraries for matrix products and attention ([27.6](../../spec/27-performance.md#276-tensors)).
- genta's custom CUDA or Triton kernels, if it has any, become `@Kernel` functions ([27.7](../../spec/27-performance.md#277-gpu-programming)), which run on CUDA, Metal, Vulkan and later ROCm and WebGPU from one source.
- Training still calls PyTorch for gradients; native tensors and PyTorch tensors share memory through DLPack on the GPU, so mixing them costs no copies.
- **Expected gain:** inference latency and throughput, deployment as one binary with no Python, and the custom kernels on every GPU vendor.

### Stage 3. Native training (Phase 5; across machines after Phase 8)

- Losses and models are `@Differentiable` ([27.8](../../spec/27-performance.md#278-automatic-differentiation)); the `ml` package supplies layers, optimizers, mixed precision and data parallelism.
- Distributed training over a `Mesh` with data, tensor and pipeline parallelism ([29.10](../../spec/29-distributed-execution.md#tensors-and-training-on-many-machines)), and checkpoints that restart on a different number of nodes.
- PyTorch is no longer needed to train or serve; it stays usable for comparison runs.
- **Expected gain:** the whole step compiled and fused, including the backward pass and the multi-task logic, and the communication schedule decided at compile time.

## 4. Multi-task requirements

A multi-task project needs more from the AI stack than a single model does. Each requirement and how Dovy meets it:

| Requirement | Dovy feature | Gap |
|---|---|---|
| A shared trunk with one head per task, heads of different shapes | Native tensors with symbolic shapes; heads are ordinary functions | |
| Per-task batches of different lengths and shapes | Symbolic dimensions in `dovy.tensor` | Ragged and nested tensors: [G11](README.md#g11-ragged-tensors) |
| Task sampling (proportional, temperature, round-robin, curriculum) | Plain Dovy code on the host, deterministic with a seeded `random` | |
| Loss weighting (uncertainty weighting, GradNorm, dynamic weight averaging) | Learnable weights are tensors like any other; GradNorm needs gradient norms per task over shared layers | Reusable pullbacks: [G10](README.md#g10-reusable-pullbacks-and-per-task-gradients) |
| Gradient surgery (PCGrad, CAGrad, MGDA) | Per-task gradients over the shared trunk from **one** forward pass, then projection | [G10](README.md#g10-reusable-pullbacks-and-per-task-gradients) |
| Many small heads and losses per step | Fusion of each chain; independent heads batched into one kernel | [G9](README.md#g9-horizontal-fusion-and-captured-launches) |
| Mixed precision (`bf16`, `f16`, `fp8`) with loss scaling | `ml` mixed precision ([27.8](../../spec/27-performance.md#278-automatic-differentiation)) | Half and 8-bit number types: [G1](README.md#g1-half-precision-and-8-bit-number-types) |
| Gradient accumulation and activation checkpointing | Compiler-chosen checkpointing and `@Checkpoint` | |
| Task-conditional control flow (routing, mixture of experts, early exit) | Compiled `if` and `match` inside differentiable code | |
| Import of existing PyTorch weights | safetensors in `ml`; DLPack for live tensors | A converter for PyTorch `state_dict` names to Dovy module paths, in `ml` |
| Export | ONNX from `ml` | |
| Reproducibility | One seeded random source per run; stated tolerances for tensor results ([21.8](../../spec/21-implementation.md)) | |

## 5. Measuring "faster"

The point of the project is a number, so the comparison is designed before the port starts.

- **Baselines:** genta as it is today in PyTorch eager mode, and with `torch.compile`, on the same hardware, data and seeds.
- **Measures:** training step time and samples per second per task mix, GPU utilization, data-loader throughput, peak device and host memory, time to first step, inference latency at batch 1 and throughput at the best batch size, and binary or image size for deployment.
- **Equivalence:** loss curves and final metrics per task within a stated tolerance of the PyTorch run, checked automatically after each stage.
- **Reproducible:** every number generated by a script in the repository, as the benchmark rules of [27.9](../../spec/27-performance.md#279-benchmark-gates) require for Dovy's own comparisons. The results join the published comparisons of chapter 27 as a real-world AI workload.

## 6. Language, compiler and runtime features it needs

| Need | Spec | Roadmap phase | Stage |
|---|---|---|---|
| Fibers, channels, concurrent stages for the data pipeline | [11](../../spec/11-concurrency.md), [28.7](../../spec/28-collections-and-streams.md#287-concurrent-stages) | 1 (done) | 1 |
| Packages, `dovy test`, compile-time evaluation, C interop (image and audio codecs) | [12](../../spec/12-modules-and-packages.md), [13](../../spec/13-annotations-and-comptime.md), [15.2](../../spec/15-interop.md#152-c) | 1 | 1 |
| LLVM release builds, `Simd` for augmentation kernels on the CPU | [27.3](../../spec/27-performance.md#273-the-release-backend), [27.5](../../spec/27-performance.md#275-simd-portable-vectors-first-class-from-the-first-release) | 2 | 1 |
| Python interop with typed stubs, DLPack | [14.6](../../spec/14-numerics-and-ai.md#146-using-numpy-and-pytorch), [15.3](../../spec/15-interop.md#153-python) | 2 | 1 |
| Half-precision types | Gap G1 | 2 | 1 |
| MLIR backend, native tensors with fusion | [21.8](../../spec/21-implementation.md), [27.6](../../spec/27-performance.md#276-tensors) | 4 | 2 |
| `gpu` package, `@Kernel` for CUDA and Metal | [27.7](../../spec/27-performance.md#277-gpu-programming) | 4 | 2 |
| Migration from Python | [16](../../spec/16-migration.md) | 4 | 2 |
| Horizontal fusion and captured launches; ragged tensors | Gaps G9, G11 | 4 | 2 |
| Automatic differentiation, the `ml` package | [27.8](../../spec/27-performance.md#278-automatic-differentiation) | 5 | 3 |
| Reusable pullbacks for per-task gradients | Gap G10 | 5 | 3 |
| Sharded tensors, collectives, training across machines | [29.10](../../spec/29-distributed-execution.md#tensors-and-training-on-many-machines) | 5 | 3 |
| `@Kernel` for Vulkan, ROCm, WebGPU | [27.7](../../spec/27-performance.md#277-gpu-programming) | 5 | 3 |

## 7. What to inventory in genta when the port starts

These answers refine the plan, and some may add gaps:

- The tasks: how many, their input modalities, output heads and losses.
- The model families and the libraries behind them (for example Hugging Face Transformers, timm, Lightning), since each library used is either rewritten or called through Python in Stage 1.
- Custom CUDA, Triton or C++ extensions. Triton kernels are block-level rather than thread-level; if genta relies on them, `@Kernel` may need a tile-level form, to be decided then.
- The multi-task method in use: loss weighting, gradient surgery, task sampling, any task routing.
- The data: formats, size, augmentation, where it lives.
- The distributed setup (DDP, FSDP, DeepSpeed), the hardware, and the deployment target for inference.
- The current profile: where a step spends its time today, which decides which stage pays off first.

## 8. Risks

| Risk | Mitigation |
|---|---|
| The AI stack is a large step of its own (Dovy-AI, in Phase 5) | Stage 1 delivers a speed-up from Phase 3, with PyTorch still doing the math |
| Numerical differences against PyTorch | Stated tolerances per operation, equivalence checks per stage, the reference MIR interpreter for disputes |
| Vendor libraries are hard to beat for large matrix products | Dovy writes its own matrix-product and attention kernels and fuses them with what surrounds them, and keeps the vendor libraries where they are faster; the rest of the gain is in everything around them |
| Unknowns in genta's code | The inventory of section 7 before Stage 1 starts |

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the documentation.
