// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// seq in C: the same pipeline written as one loop. Chapter 28.11 holds a
// `Seq` pipeline to the hand-written loop, and a Dovy loop checks its
// `Int` arithmetic for overflow, so this one does too, as a C program
// that must not wrap would.

#include <stdio.h>
#include <stdlib.h>

static void overflow(void) {
    fputs("integer overflow\n", stderr);
    exit(1);
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    long long total = 0;
    for (long long i = 0; i < size; i++) {
        long long x;
        if (__builtin_mul_overflow(i, 3LL, &x) || __builtin_add_overflow(x, 1LL, &x)) overflow();
        if (x % 5 == 0) continue;
        if (__builtin_add_overflow(total, x % 1009, &total)) overflow();
    }
    printf("%lld\n", total);
    return 0;
}
