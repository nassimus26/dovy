// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

#include <metal_stdlib>
using namespace metal;

kernel void axpy2(constant float &a [[buffer(0)]], const device float *x [[buffer(1)]], device float *y [[buffer(2)]],
                 uint3 at [[thread_position_in_grid]]) {
    y[at.x] = a * x[at.x] + y[at.x];
}
