// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// matmul in C, written as main.dovy is: three arrays, the same three loops.

#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 20;
    double *a = malloc(n * n * sizeof(double)), *b = malloc(n * n * sizeof(double)), *c = calloc(n * n, sizeof(double));
    for (long long i = 0; i < n * n; i++) {
        a[i] = (double)(i % 7 + 1);
        b[i] = (double)(i % 5 - 1);
    }
    for (long long i = 0; i < n; i++)
        for (long long k = 0; k < n; k++) {
            double x = a[i * n + k];
            for (long long j = 0; j < n; j++) c[i * n + j] = c[i * n + j] + x * b[k * n + j];
        }
    double sum = 0, trace = 0;
    for (long long i = 0; i < n * n; i++) sum += c[i];
    for (long long i = 0; i < n; i++) trace += c[i * n + i];
    printf("%lld %lld\n", (long long)sum, (long long)trace);
    return 0;
}
