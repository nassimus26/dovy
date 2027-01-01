// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// What the CUDA and the HIP kernel share.

// A `GpuSlice`, as `args.slice` passes it: one parameter.
template <class T> struct Slice {
    T *data;
    long long count;
};

static __device__ __forceinline__ float axpy_of(float a, float x, float y) { return a * x + y; }
