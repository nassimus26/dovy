// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// matmul in C at its best: the three loops of reference.c, with four turns
// of the middle one done together.

#include <stdio.h>
#include <stdlib.h>

// Four rows of `b` at a time, so that a row of `c` is read and written once
// for the four.
static void add_rows(long long n, double *restrict c, const double *restrict x, const double *restrict b) {
    double x0 = x[0], x1 = x[1], x2 = x[2], x3 = x[3];
    const double *b1 = b + n, *b2 = b1 + n, *b3 = b2 + n;
    for (long long j = 0; j < n; j++) c[j] = c[j] + x0 * b[j] + x1 * b1[j] + x2 * b2[j] + x3 * b3[j];
}

int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 20;
    double *a = malloc(n * n * sizeof(double)), *b = malloc(n * n * sizeof(double)), *c = calloc(n * n, sizeof(double));
    for (long long i = 0; i < n * n; i++) {
        a[i] = (double)(i % 7 + 1);
        b[i] = (double)(i % 5 - 1);
    }
    for (long long i = 0; i < n; i++) {
        long long k = 0;
        for (; k + 4 <= n; k += 4) add_rows(n, c + i * n, a + i * n + k, b + k * n);
        for (; k < n; k++)
            for (long long j = 0; j < n; j++) c[i * n + j] += a[i * n + k] * b[k * n + j];
    }
    double sum = 0, trace = 0;
    for (long long i = 0; i < n * n; i++) sum += c[i];
    for (long long i = 0; i < n; i++) trace += c[i * n + i];
    printf("%lld %lld\n", (long long)sum, (long long)trace);
    return 0;
}
