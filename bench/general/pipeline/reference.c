// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// pipeline in C: the same work as one loop, which is what a fused
// pipeline compiles to.

#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000, x = 1;
    long long *xs = malloc(size * sizeof *xs);
    for (long long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        xs[i] = x % 100000;
    }
    long long result = 0;
    for (long long round = 1; round <= 10; round++) {
        long long r = 0;
        for (long long i = 0; i < size; i++) {
            long long v = xs[i] * round + 1;
            if (v % 2 == 0) r = (r + v / 2) % 1000000007;
        }
        result = (result + r) % 1000000007;
    }
    printf("%lld\n", result);
    return 0;
}
