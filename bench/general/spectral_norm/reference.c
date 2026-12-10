// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// spectral-norm in plain C, the reference for main.dovy.

#include <math.h>
#include <stdio.h>
#include <stdlib.h>

static double a(long long i, long long j) { return 1.0 / (double)((i + j) * (i + j + 1) / 2 + i + 1); }

static void times(long long n, const double *v, double *out) {
    for (long long i = 0; i < n; i++) {
        double sum = 0;
        for (long long j = 0; j < n; j++) sum += a(i, j) * v[j];
        out[i] = sum;
    }
}

static void times_transposed(long long n, const double *v, double *out) {
    for (long long i = 0; i < n; i++) {
        double sum = 0;
        for (long long j = 0; j < n; j++) sum += a(j, i) * v[j];
        out[i] = sum;
    }
}

static void times_ata(long long n, const double *v, double *out, double *tmp) {
    times(n, v, tmp);
    times_transposed(n, tmp, out);
}

int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 100;
    double *u = malloc(n * sizeof *u), *v = malloc(n * sizeof *v), *tmp = malloc(n * sizeof *tmp);
    for (long long i = 0; i < n; i++) u[i] = 1, v[i] = 0, tmp[i] = 0;
    for (int k = 0; k < 10; k++) {
        times_ata(n, u, v, tmp);
        times_ata(n, v, u, tmp);
    }
    double vbv = 0, vv = 0;
    for (long long i = 0; i < n; i++) vbv += u[i] * v[i], vv += v[i] * v[i];
    printf("%.17g\n", sqrt(vbv / vv));
    return 0;
}
