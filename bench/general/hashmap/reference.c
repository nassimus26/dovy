// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// hashmap in C: an open-addressing table of integer keys, grown by
// doubling, the work of main.dovy.

#include <stdio.h>
#include <stdlib.h>

typedef struct { long *keys; long *vals; char *used; long cap, len; } map;

static unsigned long mix(long k) {
    unsigned long h = (unsigned long)k * 0x9E3779B97F4A7C15ul;
    return h ^ (h >> 32);
}

static long *slot(map *m, long k, int insert) {
    unsigned long i = mix(k) & (m->cap - 1);
    while (m->used[i]) {
        if (m->keys[i] == k) return &m->vals[i];
        i = (i + 1) & (m->cap - 1);
    }
    if (!insert) return NULL;
    m->used[i] = 1, m->keys[i] = k, m->vals[i] = 0, m->len++;
    return &m->vals[i];
}

static void grow(map *m) {
    map n = {calloc(m->cap * 2, sizeof(long)), calloc(m->cap * 2, sizeof(long)), calloc(m->cap * 2, 1), m->cap * 2, 0};
    for (long i = 0; i < m->cap; i++)
        if (m->used[i]) *slot(&n, m->keys[i], 1) = m->vals[i];
    free(m->keys), free(m->vals), free(m->used);
    *m = n;
}

int main(int argc, char **argv) {
    long size = argc > 1 ? atol(argv[1]) : 1000, range = size / 2 + 1;
    map m = {calloc(8, sizeof(long)), calloc(8, sizeof(long)), calloc(8, 1), 8, 0};
    long x = 1;
    for (long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        if ((m.len + 1) * 4 > m.cap * 3) grow(&m);
        *slot(&m, x % range, 1) += 1;
    }
    long hits = 0, total = 0;
    for (long k = 0; k < range; k++) {
        long *c = slot(&m, k, 0);
        if (c) hits++, total += *c * k % 1000;
    }
    printf("%ld %ld %ld\n", m.len, hits, total);
    return 0;
}
