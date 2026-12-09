// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// sort in C: the records sorted stably by score (qsort with the id as a
// tie-break, which gives the same order), then the integers.

#include <stdio.h>
#include <stdlib.h>

typedef struct { long id, score; } record;

static int by_score(const void *a, const void *b) {
    const record *x = a, *y = b;
    if (x->score != y->score) return x->score < y->score ? -1 : 1;
    return x->id < y->id ? -1 : x->id > y->id;
}

static int by_value(const void *a, const void *b) {
    long x = *(const long *)a, y = *(const long *)b;
    return x < y ? -1 : x > y;
}

int main(int argc, char **argv) {
    long size = argc > 1 ? atol(argv[1]) : 1000;
    record *records = malloc(size * sizeof *records);
    long *numbers = malloc(size * sizeof *numbers), x = 1;
    for (long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        records[i] = (record){i, x % 1000};
        numbers[i] = x;
    }
    qsort(records, size, sizeof *records, by_score);
    long check = 0;
    for (long i = 0; i < size; i++) check = (check * 31 + records[i].id) % 1000000007;
    qsort(numbers, size, sizeof *numbers, by_value);
    printf("%ld %ld %ld %ld\n", check, numbers[0], numbers[size / 2], numbers[size - 1]);
    return 0;
}
