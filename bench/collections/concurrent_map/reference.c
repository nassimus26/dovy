// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// concurrent-map in C: an open-addressing table of integers whose
// readers take a read lock for each lookup, as a concurrent map without
// contention does.

#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>

static long long *keys, *values;
static size_t cap;
static pthread_rwlock_t lock = PTHREAD_RWLOCK_INITIALIZER;

static size_t slot_of(long long k) {
    unsigned long long h = (unsigned long long)k * 0x9E3779B97F4A7C15ULL;
    return (size_t)(h >> 20) & (cap - 1);
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    long long n = size / 4 + 1;
    cap = 16;
    while (cap < (size_t)n * 2) cap *= 2;
    keys = malloc(cap * sizeof *keys);
    values = malloc(cap * sizeof *values);
    for (size_t i = 0; i < cap; i++) keys[i] = -1;
    for (long long k = 0; k < n; k++) {
        pthread_rwlock_wrlock(&lock);
        size_t i = slot_of(k);
        while (keys[i] != -1 && keys[i] != k) i = (i + 1) & (cap - 1);
        keys[i] = k, values[i] = k * 3;
        pthread_rwlock_unlock(&lock);
    }
    long long sum = 0, x = 1;
    for (long long r = 0; r < size; r++) {
        x = x * 48271 % 2147483647;
        long long k = x % n;
        pthread_rwlock_rdlock(&lock);
        size_t i = slot_of(k);
        while (keys[i] != -1 && keys[i] != k) i = (i + 1) & (cap - 1);
        if (keys[i] == k) sum += values[i];
        pthread_rwlock_unlock(&lock);
    }
    printf("%lld\n", sum);
    return 0;
}
