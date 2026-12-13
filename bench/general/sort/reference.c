// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// sort in C: the records sorted stably by score, then the integers, each
// with a merge sort written for its type, as a C program that cares about
// the time writes it. `qsort` calls its comparison through a pointer for
// every pair, which the other languages' sorts do not: with it this
// program took about twice as long (bench/results/HISTORY.md).

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { long long id, score; } record;

// A stable merge sort of `n` elements of type T ordered by LESS(a, b),
// with insertion sort for runs of 16 and one buffer of `n` elements.
#define MERGE_SORT(NAME, T, LESS)                                            \
    static void NAME(T *a, long long n) {                                    \
        T *buf = malloc((n > 0 ? n : 1) * sizeof *buf);                      \
        for (long long lo = 0; lo < n; lo += 16) {                           \
            long long hi = lo + 16 < n ? lo + 16 : n;                        \
            for (long long i = lo + 1; i < hi; i++) {                        \
                T v = a[i];                                                  \
                long long j = i;                                             \
                while (j > lo && LESS(v, a[j - 1])) { a[j] = a[j - 1]; j--; } \
                a[j] = v;                                                    \
            }                                                                \
        }                                                                    \
        T *src = a, *dst = buf;                                              \
        for (long long width = 16; width < n; width *= 2) {                  \
            for (long long lo = 0; lo < n; lo += 2 * width) {                \
                long long mid = lo + width < n ? lo + width : n;             \
                long long hi = lo + 2 * width < n ? lo + 2 * width : n;      \
                long long i = lo, j = mid, k = lo;                           \
                while (i < mid && j < hi) dst[k++] = LESS(src[j], src[i]) ? src[j++] : src[i++]; \
                while (i < mid) dst[k++] = src[i++];                         \
                while (j < hi) dst[k++] = src[j++];                          \
            }                                                                \
            T *t = src; src = dst; dst = t;                                  \
        }                                                                    \
        if (src != a) memcpy(a, src, n * sizeof *a);                         \
        free(buf);                                                           \
    }

#define SCORE_LESS(x, y) ((x).score < (y).score)
#define VALUE_LESS(x, y) ((x) < (y))
MERGE_SORT(sort_records, record, SCORE_LESS)
MERGE_SORT(sort_numbers, long long, VALUE_LESS)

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
