// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// hashmap in C at its best: an open-addressing table of integer keys, made
// large enough for every key of the range, which is known.

#include <stdio.h>
#include <stdlib.h>

// Each key beside its value, so that a lookup reads one cache line; a value
// of 0 marks an empty place, since only counts from 1 up are stored.
typedef struct { long long key, value; } entry;
typedef struct { entry *entries; long long cap, len; int shift; } map;

static map map_for(long long keys) {
    int bits = 4;
    while ((1LL << bits) * 3 < keys * 4) bits++;
    return (map){calloc(1LL << bits, sizeof(entry)), 1LL << bits, 0, 64 - bits};
}

static entry *find(const map *m, long long key) {
    unsigned long long i = (unsigned long long)key * 0x9E3779B97F4A7C15ull >> m->shift;
    while (m->entries[i].value && m->entries[i].key != key) i = (i + 1) & (m->cap - 1);
    return &m->entries[i];
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000, range = size / 2 + 1;
    map m = map_for(range);
    long long x = 1;
    for (long long i = 0; i < size; i++) {
        x = x * 48271 % 2147483647;
        entry *e = find(&m, x % range);
        if (!e->value) e->key = x % range, m.len++;
        e->value++;
    }
    long long hits = 0, total = 0;
    for (long long k = 0; k < range; k++) {
        entry *e = find(&m, k);
        if (e->value) hits++, total += e->value * k % 1000;
    }
    printf("%lld %lld %lld\n", m.len, hits, total);
    return 0;
}
