# Status

Dovy-AI, step 5.4 of the [roadmap](../../spec/roadmap.md), is about 93% done (checked on 2027-01-02). Everything marked done is on `main` with its tests passing.

| Item | Done | Weight |
|---|---|---|
| Native tensors on the CPU (views, broadcasting, reductions, `softmax`, `.npy`), packed matrix products on every core, vector `exp`, `tanh` and GELU, ragged tensors; `@Fused` element-wise functions compiled through MLIR (`dovy.tensor` graph, `linalg`, `mlir-opt`) into one kernel, with `exp`, `tanh`, `log`, `log1p`, `sin` and `cos` of `f32` on vector polynomials inside it (`exp` and `tanh` the bits of `tensor`'s); several tensors, sums and means (of all the elements, along an axis, by the rows of ragged tensors) returned from one loop; chains of operations written on `f32` tensors computed in one pass without `@Fused`; kernels for GPUs through MLIR in the `dovy.kernel` dialect (`DOVY_KERNELS=mlir`); MLIR's tools as a toolchain component (`dovy toolchain mlir`; built for Linux, macOS and Windows); chains across functions, and graphs built at run time computed in one pass (`tensor.deferred`); the component published with a release left | 97% | 24% |
| The `gpu` package: `@Kernel` compiled to PTX and Metal source, launched through the CUDA driver or run on the CPU with the same checks, with the mathematical functions of `f32` and `f64` inside kernels within stated tolerances, the block's shared memory and barrier, and Dovy's own matrix-product, softmax, layer-normalization and fused attention kernels, forward and backward (done); Metal launches, products through cuBLAS and rocBLAS, tensors on a device, every layer of `ml` training there, and a chain of element-wise operations compiled to one kernel (done); run and measured on Apple GPUs through Metal, checked on a software Vulkan driver and on a stand-in for CUDA; kernels to CUDA and ROCm through MLIR as well; the runs on NVIDIA and AMD hardware and their measurements left | 85% | 16% |
| Operations for one backend: capabilities, kernel variants compared with the portable kernel in tests, `@Op` with an implementation for each backend, kernels loaded from a vendor's files or built from its sources with the program, tensors kept in `bf16` for the backward pass, `dovy test --device` (done); the packages `gpu.cuda`, `gpu.rocm`, `gpu.metal`, `gpu.vulkan` and `gpu.webgpu` with the operations of a warp, a wave, a SIMD group or a subgroup (done); the vendors' fused graphs and the matrix units left | 85% | 4% |
| Several GPUs in one program: each opened by its place, name or identifier, copies between them, and replicas of a model trained as one, through NCCL or RCCL where it is installed (done); a run on two real GPUs left | 92% | to be set |
| Automatic differentiation as a compiled transform and the `ml` package: layers, losses, optimizers, mixed precision, data loading on fibers, safetensors, per-task gradients, data-parallel training over cores and machines | Done | 15% |
| The layer library at PyTorch's breadth: convolution, pooling, normalization, attention and transformers, recurrent layers, quantization | 96% | 6% |
| Training memory: pullbacks that keep only what they read, `wrt`, `valueAndStep`, `@Checkpoint`, `@MemoryBudget`, in-place updates, fused backward kernels | 97% | 8% |
| Migration from Python: profiling, the porting kit, `compat.py`, the PyTorch mapping, `dovy migrate --from python` | Done | 7% |
| Classical machine learning: the native `learn` package (done, checked against scikit-learn: nearly all of what its users commonly take), its porting pair and benchmark, and the typed `python.sklearn` binding | Done | 7% |
| Benchmark against PyTorch on the reference models: run and published on the CPU against PyTorch and JAX, training and inference, with the largest batch that fits; on the CPU a training step is faster than PyTorch's on seven models of eight and level on the largest; CUDA and Metal left | 85% | 6% |
| genta rewritten in Dovy, its results matched and its step time measured against PyTorch: every task ported and trained, five of them measured on an Apple GPU at 0.18 to 0.40 of PyTorch's time for an update with less memory; the audio and picture steps on the CPU, where PyTorch is faster, and tools around the training left | 85% | 7% |

The weights are the roadmap's; the roadmap is the authority when the two differ.

## Data science bindings

| Library | Status |
|---|---|
| NumPy, pandas, Polars, matplotlib, SciPy, ONNX and ONNX Runtime, OpenCV, XGBoost, LightGBM | Bound |
| Jupyter kernel | Cells run once, in one process kept between them (macOS, Linux) |
| Hugging Face | Partly bound |
| scikit-learn | Native, as the `learn` package ([Classical machine learning](classical-machine-learning.md)), and bound, as `python.sklearn` |

## Done when

The reference models train to PyTorch's accuracy with a lower step time and a lower peak memory on CPU, CUDA and Metal, genta runs natively with its results matched, and the benchmarks are published with the cases Dovy loses.


---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
