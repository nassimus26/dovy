// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Once: LLVM 22 includes it twice.
#pragma once

// What `clang` is given before a `.hip` file of `[gpu] sources`: the words of
// the language, and nothing of ROCm's libraries.

#define __global__ __attribute__((global))
#define __device__ __attribute__((device))
#define __host__ __attribute__((host))
#define __shared__ __attribute__((shared))
#define __constant__ __attribute__((constant))
#define __forceinline__ __inline__ __attribute__((always_inline))
struct dim3 { unsigned x, y, z; };
struct uint3 { unsigned x, y, z; };

struct __dovy_thread { __declspec(property(get = gx)) unsigned x; __declspec(property(get = gy)) unsigned y; __declspec(property(get = gz)) unsigned z;
  __device__ unsigned gx() const { return __builtin_amdgcn_workitem_id_x(); } __device__ unsigned gy() const { return __builtin_amdgcn_workitem_id_y(); } __device__ unsigned gz() const { return __builtin_amdgcn_workitem_id_z(); } };
struct __dovy_block { __declspec(property(get = gx)) unsigned x; __declspec(property(get = gy)) unsigned y; __declspec(property(get = gz)) unsigned z;
  __device__ unsigned gx() const { return __builtin_amdgcn_workgroup_id_x(); } __device__ unsigned gy() const { return __builtin_amdgcn_workgroup_id_y(); } __device__ unsigned gz() const { return __builtin_amdgcn_workgroup_id_z(); } };
struct __dovy_size { __declspec(property(get = gx)) unsigned x; __declspec(property(get = gy)) unsigned y; __declspec(property(get = gz)) unsigned z;
  __device__ unsigned gx() const { return __builtin_amdgcn_workgroup_size_x(); } __device__ unsigned gy() const { return __builtin_amdgcn_workgroup_size_y(); } __device__ unsigned gz() const { return __builtin_amdgcn_workgroup_size_z(); } };
struct __dovy_grid { __declspec(property(get = gx)) unsigned x; __declspec(property(get = gy)) unsigned y; __declspec(property(get = gz)) unsigned z;
  __device__ unsigned gx() const { return __builtin_amdgcn_grid_size_x() / __builtin_amdgcn_workgroup_size_x(); } __device__ unsigned gy() const { return __builtin_amdgcn_grid_size_y() / __builtin_amdgcn_workgroup_size_y(); } __device__ unsigned gz() const { return __builtin_amdgcn_grid_size_z() / __builtin_amdgcn_workgroup_size_z(); } };
extern const __device__ __attribute__((weak)) __dovy_thread threadIdx;
extern const __device__ __attribute__((weak)) __dovy_block blockIdx;
extern const __device__ __attribute__((weak)) __dovy_size blockDim;
extern const __device__ __attribute__((weak)) __dovy_grid gridDim;
#define __syncthreads() __builtin_amdgcn_s_barrier()
