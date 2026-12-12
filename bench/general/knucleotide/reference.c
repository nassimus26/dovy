// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// k-nucleotide in C: the k-mers' two-bit codes counted in an
// open-addressing table grown by doubling, the table of the hashmap
// benchmark.

#include <stdio.h>
#include <stdlib.h>

typedef struct { long long *keys; long long *vals; char *used; long long cap, len; } map;

static unsigned long long mix(long long k) {
    unsigned long long h = (unsigned long long)k * 0x9E3779B97F4A7C15ull;
    return h ^ (h >> 32);
}

static long long *slot(map *m, long long k, int insert) {
    unsigned long long i = mix(k) & (m->cap - 1);
    while (m->used[i]) {
        if (m->keys[i] == k) return &m->vals[i];
        i = (i + 1) & (m->cap - 1);
    }
    if (!insert) return NULL;
    m->used[i] = 1, m->keys[i] = k, m->vals[i] = 0, m->len++;
    return &m->vals[i];
}

static void grow(map *m) {
    map n = {calloc(m->cap * 2, sizeof(long long)), calloc(m->cap * 2, sizeof(long long)), calloc(m->cap * 2, 1), m->cap * 2, 0};
    for (long long i = 0; i < m->cap; i++)
        if (m->used[i]) *slot(&n, m->keys[i], 1) = m->vals[i];
    free(m->keys), free(m->vals), free(m->used);
    *m = n;
}

static map count(const long long *seq, long long n, int k) {
    map m = {calloc(8, sizeof(long long)), calloc(8, sizeof(long long)), calloc(8, 1), 8, 0};
    long long mask = (1LL << (2 * k)) - 1, key = 0;
    for (long long i = 0; i < n; i++) {
        key = ((key << 2) | seq[i]) & mask;
        if (i >= k - 1) {
            if ((m.len + 1) * 4 > m.cap * 3) grow(&m);
            *slot(&m, key, 1) += 1;
        }
    }
    return m;
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    long long *seq = malloc(size * sizeof(long long));
    long long x = 1;
    for (long long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        seq[i] = x / 8 % 4;
    }
    static const long long target[] = {2, 2, 3, 0, 3, 3, 3, 3, 0, 0, 3, 3, 3, 0, 3, 0, 2, 3};
    static const int ks[] = {1, 2, 3, 4, 6, 12, 18};
    for (int t = 0; t < 7; t++) {
        int k = ks[t];
        map m = count(seq, size, k);
        long long best = 0;
        for (long long i = 0; i < m.cap; i++)
            if (m.used[i] && m.vals[i] > best) best = m.vals[i];
        long long key = 0;
        for (int j = 0; j < k; j++) key = (key << 2) | target[j];
        long long *c = slot(&m, key, 0);
        printf("%d %lld %lld %lld\n", k, m.len, best, c ? *c : 0);
        free(m.keys), free(m.vals), free(m.used);
    }
    return 0;
}
