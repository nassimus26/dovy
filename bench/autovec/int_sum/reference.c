// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The reference for main.dovy: the same plain loop, vectorized by clang,
// without overflow checks.

#include <stdio.h>
#include <stdlib.h>

static long long total(long long n, const long long *xs) {
    long long sum = 0;
    for (long long i = 0; i < n; i++) sum += xs[i];
    return sum;
}

int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 1000;
    long long *xs = malloc(n * sizeof *xs);
    for (long long i = 0; i < n; i++) xs[i] = i % 1000 - 500;
    long long all = 0;
    for (int k = 0; k < 500; k++) all += total(n, xs) + k;
    printf("%lld\n", all);
    return 0;
}
