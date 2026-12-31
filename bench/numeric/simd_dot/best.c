// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product in C at its best: four vectors of 8 lanes, each with its
// own running sum, and fused multiply-adds.

#include <immintrin.h>
#include <stdio.h>
#include <stdlib.h>

static float dot(long long n, const float *a, const float *b) {
    __m256 s0 = _mm256_setzero_ps(), s1 = s0, s2 = s0, s3 = s0;
    long long i = 0;
    for (; i + 32 <= n; i += 32) {
        s0 = _mm256_fmadd_ps(_mm256_loadu_ps(a + i), _mm256_loadu_ps(b + i), s0);
        s1 = _mm256_fmadd_ps(_mm256_loadu_ps(a + i + 8), _mm256_loadu_ps(b + i + 8), s1);
        s2 = _mm256_fmadd_ps(_mm256_loadu_ps(a + i + 16), _mm256_loadu_ps(b + i + 16), s2);
        s3 = _mm256_fmadd_ps(_mm256_loadu_ps(a + i + 24), _mm256_loadu_ps(b + i + 24), s3);
    }
    float lanes[8], sum = 0;
    _mm256_storeu_ps(lanes, _mm256_add_ps(_mm256_add_ps(s0, s1), _mm256_add_ps(s2, s3)));
    for (; i < n; i++) lanes[i % 8] += a[i] * b[i];
    for (int k = 0; k < 8; k++) sum += lanes[k];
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
