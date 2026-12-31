// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// spectral-norm in C at its best: the terms of a row four at a time.

#include <immintrin.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

static void multiply(long long n, const double *restrict v, double *restrict out, int transposed) {
    const __m256d one = _mm256_set1_pd(1), half = _mm256_set1_pd(0.5), four = _mm256_set1_pd(4);
    for (long long i = 0; i < n; i++) {
        __m256d row = _mm256_set1_pd((double)i), column = _mm256_setr_pd(0, 1, 2, 3), sum = _mm256_setzero_pd();
        long long j = 0;
        for (; j + 4 <= n; j += 4) {
            __m256d d = _mm256_add_pd(row, column);
            __m256d a = _mm256_mul_pd(_mm256_mul_pd(d, _mm256_add_pd(d, one)), half);
            a = _mm256_add_pd(_mm256_add_pd(a, transposed ? column : row), one);
            sum = _mm256_add_pd(sum, _mm256_div_pd(_mm256_loadu_pd(v + j), a));
            column = _mm256_add_pd(column, four);
        }
        double lanes[4];
        _mm256_storeu_pd(lanes, sum);
        double total = lanes[0] + lanes[1] + lanes[2] + lanes[3];
        for (; j < n; j++) total += v[j] / (double)((i + j) * (i + j + 1) / 2 + (transposed ? j : i) + 1);
        out[i] = total;
    }
}

int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 100;
    double *u = malloc(n * sizeof *u), *v = malloc(n * sizeof *v), *tmp = malloc(n * sizeof *tmp);
    for (long long i = 0; i < n; i++) u[i] = 1;
    for (int k = 0; k < 10; k++) {
        multiply(n, u, tmp, 0), multiply(n, tmp, v, 1);
        multiply(n, v, tmp, 0), multiply(n, tmp, u, 1);
    }
    double vbv = 0, vv = 0;
    for (long long i = 0; i < n; i++) vbv += u[i] * v[i], vv += v[i] * v[i];
    printf("%.17g\n", sqrt(vbv / vv));
    return 0;
}
