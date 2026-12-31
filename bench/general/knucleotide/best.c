// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// k-nucleotide in C at its best: a base in a byte, and the k-mers' two-bit
// codes counted in an open-addressing table made large enough from the
// start: there are no more k-mers than places in the sequence, nor than 4^k.

#include <stdio.h>
#include <stdlib.h>

// Each key beside its value, so that a lookup reads one cache line; a value
// of 0 marks an empty place, since only counts from 1 up are stored.
typedef struct { long long key, value; } entry;
typedef struct { entry *entries; long long cap, len; int shift; } map;

static map map_for(long long keys) {
    int bits = 4;
    while ((1LL << bits) < keys * 2) bits++;
    return (map){calloc(1LL << bits, sizeof(entry)), 1LL << bits, 0, 64 - bits};
}

static entry *find(const map *m, long long key) {
    unsigned long long i = (unsigned long long)key * 0x9E3779B97F4A7C15ull >> m->shift;
    while (m->entries[i].value && m->entries[i].key != key) i = (i + 1) & (m->cap - 1);
    return &m->entries[i];
}

static map count(const unsigned char *seq, long long n, int k) {
    map m = map_for(k < 16 && 1LL << (2 * k) < n ? 1LL << (2 * k) : n);
    long long mask = (1LL << (2 * k)) - 1, key = 0;
    for (long long i = 0; i < n; i++) {
        key = ((key << 2) | seq[i]) & mask;
        if (i < k - 1) continue;
        entry *e = find(&m, key);
        if (!e->value) e->key = key, m.len++;
        e->value++;
    }
    return m;
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    unsigned char *seq = malloc(size);
    long long x = 1;
    for (long long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        seq[i] = (unsigned char)(x / 8 % 4);
    }
    static const long long target[] = {2, 2, 3, 0, 3, 3, 3, 3, 0, 0, 3, 3, 3, 0, 3, 0, 2, 3};
    static const int ks[] = {1, 2, 3, 4, 6, 12, 18};
    for (int t = 0; t < 7; t++) {
        int k = ks[t];
        map m = count(seq, size, k);
        long long best = 0, key = 0;
        for (long long i = 0; i < m.cap; i++)
            if (m.entries[i].value > best) best = m.entries[i].value;
        for (int j = 0; j < k; j++) key = (key << 2) | target[j];
        printf("%d %lld %lld %lld\n", k, m.len, best, find(&m, key)->value);
        free(m.entries);
    }
    return 0;
}
