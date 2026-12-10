// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Clamping in place with 8-lane vectors (clang and GCC vector
// extensions and clang's element-wise builtins), the reference for main.dovy: full vectors, then the tail.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef float f32x8 __attribute__((vector_size(32)));

#define clamp8(v, lo, hi) __builtin_elementwise_min(__builtin_elementwise_max(v, lo), hi)

static void clamp_all(long long n, float *xs, float lo, float hi) {
    f32x8 l = lo - (f32x8){0}, h = hi - (f32x8){0};
    long long i = 0;
    for (; i + 8 <= n; i += 8) {
        f32x8 v;
        memcpy(&v, xs + i, sizeof v);
        v = clamp8(v, l, h);
        memcpy(xs + i, &v, sizeof v);
    }
    if (i < n) {
        f32x8 v = {0};
        memcpy(&v, xs + i, (n - i) * sizeof(float));
        v = clamp8(v, l, h);
        memcpy(xs + i, &v, (n - i) * sizeof(float));
    }
}

int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 1000;
    float *xs = malloc(n * sizeof *xs);
    for (long long i = 0; i < n; i++) xs[i] = (float)(i % 23) - 11.0f;
    double total = 0;
    for (int k = 0; k < 200; k++) {
        float bound = (float)(10 - k % 10);
        clamp_all(n, xs, -bound, bound);
        total += (double)xs[k % n];
    }
    double sum = 0;
    for (long long i = 0; i < n; i++) sum += (double)xs[i];
    printf("%.17g\n%.17g\n", total, sum);
    return 0;
}
