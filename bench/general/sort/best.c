// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// sort in C at its best: both sorted by a radix sort of eight bits a pass,
// least significant first, which is stable; a pass whose digit is the same
// for every element is left out.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { long long id, score; } record;

// The keys are not negative.
#define RADIX_SORT(NAME, T, KEY)                                             \
    static void NAME(T *a, long long n) {                                    \
        T *src = a, *dst = malloc((n > 0 ? n : 1) * sizeof *dst), *buf = dst; \
        static long long counts[8][256];                                     \
        memset(counts, 0, sizeof counts);                                    \
        for (long long i = 0; i < n; i++)                                    \
            for (int b = 0; b < 8; b++) counts[b][(KEY(a[i]) >> (8 * b)) & 255]++; \
        for (int b = 0; b < 8; b++) {                                        \
            long long *c = counts[b], at = 0;                                \
            if (n == 0 || c[(KEY(a[0]) >> (8 * b)) & 255] == n) continue;    \
            for (int d = 0; d < 256; d++) { long long k = c[d]; c[d] = at; at += k; } \
            for (long long i = 0; i < n; i++) dst[c[(KEY(src[i]) >> (8 * b)) & 255]++] = src[i]; \
            T *t = src; src = dst; dst = t;                                  \
        }                                                                    \
        if (src != a) memcpy(a, src, n * sizeof *a);                         \
        free(buf);                                                           \
    }

#define SCORE(r) ((unsigned long long)(r).score)
#define VALUE(v) ((unsigned long long)(v))
RADIX_SORT(sort_records, record, SCORE)
RADIX_SORT(sort_numbers, long long, VALUE)

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    record *records = malloc(size * sizeof *records);
    long long *numbers = malloc(size * sizeof *numbers), x = 1;
    for (long long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        records[i] = (record){i, x % 1000};
        numbers[i] = x;
    }
    sort_records(records, size);
    long long check = 0;
    for (long long i = 0; i < size; i++) check = (check * 31 + records[i].id) % 1000000007;
    sort_numbers(numbers, size);
    printf("%lld %lld %lld %lld\n", check, numbers[0], numbers[size / 2], numbers[size - 1]);
    return 0;
}
