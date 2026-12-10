// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product with 8-lane vectors (clang and GCC vector extensions,
// which compile to the target's SIMD instructions), the reference for
// main.dovy: full vectors, then the tail with zeros past the end.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef float f32x8 __attribute__((vector_size(32)));

static float dot(long long n, const float *a, const float *b) {
    f32x8 acc = {0};
    long long i = 0;
    for (; i + 8 <= n; i += 8) {
        f32x8 x, y;
        memcpy(&x, a + i, sizeof x);
        memcpy(&y, b + i, sizeof y);
        acc = x * y + acc;
    }
    if (i < n) {
        f32x8 x = {0}, y = {0};
        memcpy(&x, a + i, (n - i) * sizeof(float));
        memcpy(&y, b + i, (n - i) * sizeof(float));
        acc = x * y + acc;
    }
    float sum = acc[0];
    for (int k = 1; k < 8; k++) sum += acc[k];
    return sum;
}

int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 1000;
    float *a = malloc(n * sizeof *a), *b = malloc(n * sizeof *b);
    for (long long i = 0; i < n; i++) a[i] = (float)(i % 7) * 0.5f, b[i] = (float)(i % 5) * 0.25f;
    double total = 0;
    for (int k = 0; k < 200; k++) total += (double)dot(n, a, b);
    printf("%.17g\n", total);
    return 0;
}
