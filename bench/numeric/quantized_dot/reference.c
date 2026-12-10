// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product of two vectors of signed bytes, summed in 32 bits, the
// reference for main.dovy: the plain loop, which clang turns into the
// target's vector instructions.

#include <stdio.h>
#include <stdlib.h>

static long long dot(long long n, const signed char *a, const signed char *b) {
    int sum = 0;
    for (long long i = 0; i < n; i++) sum += (int)a[i] * (int)b[i];
    return sum;
}

int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 1000;
    signed char *a = malloc(n), *b = malloc(n);
    for (long long i = 0; i < n; i++) a[i] = (signed char)(i % 251 - 125), b[i] = (signed char)(i % 241 - 120);
    long long total = 0;
    for (int k = 0; k < 1000; k++) total += dot(n, a, b);
    printf("%lld\n", total);
    return 0;
}
