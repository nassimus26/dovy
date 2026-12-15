// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// set in C: an open-addressing hash set of integers with tombstones,
// doubled at half full.

#include <stdio.h>
#include <stdlib.h>

#define EMPTY (-1)
#define GONE (-2)
static long long *table;
static size_t cap, used, count;

static size_t slot_of(long long k) {
    unsigned long long h = (unsigned long long)k * 0x9E3779B97F4A7C15ULL;
    return (size_t)(h >> 20) & (cap - 1);
}

static void grow(void);

static void add(long long k) {
    if ((used + 1) * 2 > cap) grow();
    size_t i = slot_of(k), tomb = (size_t)-1;
    while (table[i] != EMPTY) {
        if (table[i] == k) return;
        if (table[i] == GONE && tomb == (size_t)-1) tomb = i;
        i = (i + 1) & (cap - 1);
    }
    if (tomb != (size_t)-1) i = tomb; else used++;
    table[i] = k;
    count++;
}

static void grow(void) {
    long long *old = table;
    size_t n = cap;
    cap = cap ? cap * 2 : 16;
    table = malloc(cap * sizeof *table);
    for (size_t i = 0; i < cap; i++) table[i] = EMPTY;
    used = count = 0;
    for (size_t i = 0; i < n; i++)
        if (old[i] >= 0) add(old[i]);
    free(old);
}

static long long *find(long long k) {
    size_t i = slot_of(k);
    while (table[i] != EMPTY) {
        if (table[i] == k) return &table[i];
        i = (i + 1) & (cap - 1);
    }
    return NULL;
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    grow();
    long long x = 1;
    for (long long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        add(x % (size * 2));
    }
    long long hits = 0;
    for (long long k = 0; k < size * 2; k++)
        if (find(k)) hits++;
    for (long long k = 0; k < size * 2; k += 3) {
        long long *s = find(k);
        if (s) { *s = GONE; count--; }
    }
    long long sum = 0;
    for (size_t i = 0; i < cap; i++)
        if (table[i] >= 0) sum += table[i] % 1000;
    printf("%lld %zu %lld\n", hits, count, sum);
    return 0;
}
