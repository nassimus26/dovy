// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// y = a x + y in CUDA.

#include "axpy.h"

extern "C" __global__ void axpy(float a, Slice<const float> x, Slice<float> y) {
    long long i = (long long)blockIdx.x * blockDim.x + threadIdx.x;
    if (i < x.count && i < y.count && i < (long long)gridDim.x * blockDim.x) y.data[i] = axpy_of(a, x.data[i], y.data[i]);
}
