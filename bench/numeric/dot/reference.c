// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The plain dot product in C, the reference for main.dovy.

#include <stdio.h>
#include <stdlib.h>

static double dot(long long n, const double *a, const double *b) {
    double sum = 0;
    for (long long i = 0; i < n; i++) sum += a[i] * b[i];
    return sum;
}

int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 1000;
    double *a = malloc(n * sizeof *a), *b = malloc(n * sizeof *b);
    for (long long i = 0; i < n; i++) a[i] = (double)(i % 7) * 0.5, b[i] = (double)(i % 5) * 0.25;
    double total = 0;
    for (int k = 0; k < 200; k++) total += dot(n, a, b);
    printf("%.17g\n", total);
    return 0;
}
