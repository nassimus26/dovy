// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Once: LLVM 22 includes it twice.
#pragma once

// What `clang` is given before a `.cu` file of `[gpu] sources` where there is
// no CUDA toolkit: the words of the language, and nothing of its libraries.

#define __global__ __attribute__((global))
#define __device__ __attribute__((device))
#define __host__ __attribute__((host))
#define __shared__ __attribute__((shared))
#define __constant__ __attribute__((constant))
#define __forceinline__ __inline__ __attribute__((always_inline))
struct dim3 { unsigned x, y, z; };
struct uint3 { unsigned x, y, z; };
#include <__clang_cuda_builtin_vars.h>
#define __syncthreads() __nvvm_barrier0()
