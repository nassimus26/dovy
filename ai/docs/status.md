# Status

Dovy-AI, step 5.4 of the [roadmap](../../spec/roadmap.md), is about 35% done (checked on 2026-12-15). Everything marked done is on `main` with its tests passing.

| Item | Done | Weight |
|---|---|---|
| Native tensors on the CPU (views, broadcasting, reductions, `softmax`, `@` on SIMD lanes, `.npy`); MLIR backend, fusion, ragged tensors and BLAS-class kernels left | 6% | 24% |
| The `gpu` package: `@Kernel` for CUDA and Metal, Dovy's own kernels, vendor libraries where faster | 0%, planned | 20% |
| Automatic differentiation as a compiled transform and the `ml` package: layers, losses, optimizers, mixed precision, data loading on fibers, safetensors, per-task gradients, data-parallel training over cores and machines | Mostly done | 26% |
| Training memory: pullbacks that keep only what they read, `wrt`, `valueAndStep`, `@Checkpoint`, `@MemoryBudget`, in-place updates, fused backward kernels | 92% | 8% |
| Migration from Python: profiling, the porting kit, `compat.py`, the PyTorch mapping, `dovy migrate --from python` | Done | 2% |
| Classical machine learning: a native `learn` package and a typed `python.sklearn` | 0%, planned | 7% |
| Benchmark against PyTorch on the reference models, on CPU, CUDA and Metal | 0%, planned | 6% |
| genta rewritten in Dovy, its results matched and its step time measured against PyTorch | 0%, planned | 7% |

The weights are the roadmap's; the roadmap is the authority when the two differ.

## Data science bindings

| Library | Status |
|---|---|
| NumPy, pandas, Polars, matplotlib, SciPy, ONNX and ONNX Runtime, OpenCV | Bound |
| Jupyter kernel, XGBoost, LightGBM, Hugging Face | Partly bound |
| scikit-learn | Planned, as the native `learn` package |

## Done when

The reference models train to PyTorch's accuracy with a lower step time and a lower peak memory on CPU, CUDA and Metal, genta runs natively with its results matched, and the benchmarks are published with the cases Dovy loses.


---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-AI's documentation.
