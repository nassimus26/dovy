// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fft in C at its best: the same radix-2 transform, with the roots of each
// pass side by side in one table (those of the pass of half width h start
// at h), so that clang can vectorize the butterflies.

#include <math.h>
#include <stdio.h>
#include <stdlib.h>

#define ROUNDS 5

static void butterflies(long long half, double *restrict ra, double *restrict ia, double *restrict rb, double *restrict ib,
                        const double *restrict wr, const double *restrict wi, double sign) {
    for (long long k = 0; k < half; k++) {
        double c = wr[k], s = sign * wi[k];
        double tr = rb[k] * c - ib[k] * s, ti = rb[k] * s + ib[k] * c;
        rb[k] = ra[k] - tr, ib[k] = ia[k] - ti;
        ra[k] += tr, ia[k] += ti;
    }
}

static void fft(double *re, double *im, long long n, const double *wr, const double *wi, int inverse) {
    long long j = 0;
    for (long long i = 1; i < n; i++) {
        long long bit = n / 2;
        while (j & bit) { j ^= bit; bit /= 2; }
        j |= bit;
        if (i < j) {
            double tr = re[i]; re[i] = re[j]; re[j] = tr;
            double ti = im[i]; im[i] = im[j]; im[j] = ti;
        }
    }
    double sign = inverse ? -1.0 : 1.0;
    for (long long half = 1; half < n; half *= 2)
        for (long long a = 0; a < n; a += 2 * half)
            butterflies(half, re + a, im + a, re + a + half, im + a + half, wr + half, wi + half, sign);
}

static double *passes(double *w, long long n) {
    double *out = calloc(n, sizeof *out);
    for (long long half = n / 2; half >= 1; half /= 2)
        for (long long k = 0; k < half; k++) out[half + k] = w[k * (n / 2 / half)];
    free(w);
    return out;
}

int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 1024;
    double *re = malloc(n * sizeof(double)), *im = malloc(n * sizeof(double));
    long long x = 1;
    for (long long k = 0; k < n; k++) {
        x = x * 48271 % 2147483647;
        re[k] = (double)(x % 2001 - 1000) / 1000.0;
        im[k] = 0.0;
    }
    double c = -1.0, s = 0.0;
    for (long long m = 2; m < n; m *= 2) {
        double half = sqrt((1.0 + c) / 2.0);
        s = m == 2 ? 1.0 : s / (2.0 * half);
        c = half;
    }
    double *wr = malloc(n / 2 * sizeof(double)), *wi = malloc(n / 2 * sizeof(double));
    double r = 1.0, i = 0.0;
    for (long long k = 0; k < n / 2; k++) {
        wr[k] = r, wi[k] = i;
        double next = r * c + i * s;
        i = i * c - r * s;
        r = next;
    }
    wr = passes(wr, n), wi = passes(wi, n);
    double scale = 1.0 / (double)n;
    for (int round = 0; round < ROUNDS; round++) {
        fft(re, im, n, wr, wi, 0);
        fft(re, im, n, wr, wi, 1);
        for (long long k = 0; k < n; k++) re[k] *= scale, im[k] *= scale;
    }
    fft(re, im, n, wr, wi, 0);
    double energy = 0.0;
    for (long long k = 0; k < n; k++) energy += re[k] * re[k] + im[k] * im[k];
    printf("%.17g %.17g %.17g\n", energy, re[1], im[1]);
    return 0;
}
