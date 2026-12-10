// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The reference for main.dovy: the same plain loop, vectorized by clang.

#include <stdio.h>
#include <stdlib.h>

static void saxpy(long long n, float a, const float *restrict x, float *restrict y) {
    for (long long i = 0; i < n; i++) y[i] = a * x[i] + y[i];
}

int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 1000;
    float *x = malloc(n * sizeof *x), *y = malloc(n * sizeof *y);
    for (long long i = 0; i < n; i++) x[i] = (float)(i % 13) * 0.25f, y[i] = (float)(i % 7);
    for (int k = 0; k < 200; k++) saxpy(n, k % 2 == 0 ? 0.5f : -0.5f, x, y);
    double sum = 0;
    for (long long i = 0; i < n; i++) sum += (double)y[i];
    printf("%.17g\n", sum);
    return 0;
}
