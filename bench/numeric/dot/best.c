// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product in C at its best: four vectors of 4 lanes, each with its
// own running sum, and fused multiply-adds.

#include <immintrin.h>
#include <stdio.h>
#include <stdlib.h>

static double dot(long long n, const double *a, const double *b) {
    __m256d s0 = _mm256_setzero_pd(), s1 = s0, s2 = s0, s3 = s0;
    long long i = 0;
    for (; i + 16 <= n; i += 16) {
        s0 = _mm256_fmadd_pd(_mm256_loadu_pd(a + i), _mm256_loadu_pd(b + i), s0);
        s1 = _mm256_fmadd_pd(_mm256_loadu_pd(a + i + 4), _mm256_loadu_pd(b + i + 4), s1);
        s2 = _mm256_fmadd_pd(_mm256_loadu_pd(a + i + 8), _mm256_loadu_pd(b + i + 8), s2);
        s3 = _mm256_fmadd_pd(_mm256_loadu_pd(a + i + 12), _mm256_loadu_pd(b + i + 12), s3);
    }
    double lanes[4], sum = 0;
    _mm256_storeu_pd(lanes, _mm256_add_pd(_mm256_add_pd(s0, s1), _mm256_add_pd(s2, s3)));
    for (; i < n; i++) lanes[i % 4] += a[i] * b[i];
    for (int k = 0; k < 4; k++) sum += lanes[k];
    return sum;
}

int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 1000;
    double *a = malloc(n * sizeof *a), *b = malloc(n * sizeof *b);
    for (long long i = 0; i < n; i++) a[i] = (double)(i % 7) * 0.5, b[i] = (double)(i % 5) * 0.25;
    double total = 0;
    for (int k = 0; k < 200; k++) total += (double)dot(n, a, b);
    printf("%.17g\n", total);
    return 0;
}
