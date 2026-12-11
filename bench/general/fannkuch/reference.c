// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// fannkuch in C, written as main.dovy is.

#include <stdio.h>
#include <stdlib.h>
int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 7;
    long long *perm = calloc(n, 8), *perm1 = calloc(n, 8), *count = calloc(n, 8);
    for (long long i = 0; i < n; i++) perm1[i] = i;
    long long maxFlips = 0, checksum = 0, permCount = 0, r = n;
    for (;;) {
        while (r != 1) { count[r - 1] = r; r--; }
        for (long long i = 0; i < n; i++) perm[i] = perm1[i];
        long long flips = 0, k;
        while ((k = perm[0]) != 0) {
            for (long long lo = 0, hi = k; lo < hi; lo++, hi--) { long long t = perm[lo]; perm[lo] = perm[hi]; perm[hi] = t; }
            flips++;
        }
        if (flips > maxFlips) maxFlips = flips;
        checksum += permCount % 2 == 0 ? flips : -flips;
        for (;;) {
            if (r == n) { printf("%lld %lld\n", checksum, maxFlips); return 0; }
            long long first = perm1[0];
            for (long long i = 0; i < r; i++) perm1[i] = perm1[i + 1];
            perm1[r] = first;
            if (--count[r] > 0) break;
            r++;
        }
        permCount++;
    }
}
