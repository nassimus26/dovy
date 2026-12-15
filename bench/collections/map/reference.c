// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// map in C: an open-addressing hash table of strings (FNV-1a, linear
// probing), doubled at half full.

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { char *key; long long value; } slot;
static slot *table;
static size_t cap, count;

static size_t hash(const char *s) {
    size_t h = 1469598103934665603ULL;
    for (; *s; s++) h = (h ^ (unsigned char)*s) * 1099511628211ULL;
    return h;
}

static slot *find(const char *key) {
    size_t i = hash(key) & (cap - 1);
    while (table[i].key && strcmp(table[i].key, key)) i = (i + 1) & (cap - 1);
    return &table[i];
}

static void grow(void) {
    slot *old = table;
    size_t n = cap;
    cap = cap ? cap * 2 : 16;
    table = calloc(cap, sizeof *table);
    for (size_t i = 0; i < n; i++)
        if (old[i].key) *find(old[i].key) = old[i];
    free(old);
}

static void set(const char *key, long long v) {
    if ((count + 1) * 2 > cap) grow();
    slot *s = find(key);
    if (!s->key) { s->key = strdup(key); count++; }
    s->value = v;
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    char k[32];
    grow();
    for (long long i = 0; i < size; i++) {
        snprintf(k, sizeof k, "key%lld", i * 31 % size);
        set(k, i);
    }
    long long found = 0, missing = 0;
    for (long long i = 0; i < size; i++) {
        snprintf(k, sizeof k, "key%lld", i);
        slot *s = find(k);
        if (s->key) found += s->value;
        snprintf(k, sizeof k, "nokey%lld", i);
        if (!find(k)->key) missing++;
    }
    long long total = 0;
    for (size_t i = 0; i < cap; i++)
        if (table[i].key) total += strlen(table[i].key) + table[i].value % 7;
    printf("%zu %lld %lld %lld\n", count, found, missing, total);
    return 0;
}
