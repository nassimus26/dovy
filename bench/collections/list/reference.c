// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// list in C: a growable array doubled when full.

#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    long long len = 0, cap = 0;
    long long *xs = NULL;
    for (long long i = 0; i < size; i++) {
        if (len == cap) xs = realloc(xs, sizeof *xs * (cap = cap ? cap * 2 : 4));
        xs[len++] = i * 7 % 1000;
    }
    long long indexed = 0, j = 0;
    for (long long i = 0; i < size; i++) {
        j = (j + 7919) % size;
        indexed += xs[j];
    }
    long long iterated = 0;
    for (long long i = 0; i < len; i++) iterated += xs[i];
    long long popped = 0;
    while (len > 0) popped += xs[--len];
    printf("%lld %lld %lld\n", indexed, iterated, popped);
    free(xs);
    return 0;
}
