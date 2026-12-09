// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// pipeline in C: the same work as one loop, which is what a fused
// pipeline compiles to.

#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    long size = argc > 1 ? atol(argv[1]) : 1000, x = 1;
    long *xs = malloc(size * sizeof *xs);
    for (long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        xs[i] = x % 100000;
    }
    long result = 0;
    for (long round = 1; round <= 10; round++) {
        long r = 0;
        for (long i = 0; i < size; i++) {
            long v = xs[i] * round + 1;
            if (v % 2 == 0) r = (r + v / 2) % 1000000007;
        }
        result = (result + r) % 1000000007;
    }
    printf("%ld\n", result);
    return 0;
}
