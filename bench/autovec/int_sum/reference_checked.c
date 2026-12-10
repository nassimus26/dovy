// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The checked sum of a list of integers as C writes it when every
// addition must be checked, as Dovy's `Int` additions are: the overflow
// builtin and an exit on overflow. Beside `reference.c`, which wraps, it
// tells what the checks cost in C from what Dovy's loop costs.

#include <stdio.h>
#include <stdlib.h>

static long long total(long long n, const long long *xs) {
    long long sum = 0;
    for (long long i = 0; i < n; i++) {
        if (__builtin_add_overflow(sum, xs[i], &sum)) {
            fputs("integer overflow\n", stderr);
            exit(70);
        }
    }
    return sum;
}

int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 1000;
    long long *xs = malloc(n * sizeof *xs);
    for (long long i = 0; i < n; i++) xs[i] = i % 1000 - 500;
    long long all = 0;
    for (int k = 0; k < 500; k++) {
        if (__builtin_add_overflow(all, total(n, xs), &all) || __builtin_add_overflow(all, (long long)k, &all)) {
            fputs("integer overflow\n", stderr);
            exit(70);
        }
    }
    printf("%lld\n", all);
    return 0;
}
