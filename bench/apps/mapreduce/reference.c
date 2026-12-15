// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// mapreduce in plain C, the reference for main.dovy: SIZE numbers split
// into four equal ranges, one OS thread each. A worker tests each of its
// numbers for primality by trial division and counts the primes per
// bucket in a hash map of its own (open addressing, grown as it fills);
// the main thread joins the workers and merges the four maps.

#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>

#define WORKERS 4
#define BUCKETS 5000

typedef struct {
    long long *keys, *vals;
    unsigned char *used;
    size_t cap, len;
} Map;

static void map_init(Map *m, size_t cap) {
    m->cap = cap;
    m->len = 0;
    m->keys = malloc(cap * sizeof(long long));
    m->vals = malloc(cap * sizeof(long long));
    m->used = calloc(cap, 1);
}

static size_t slot(const Map *m, long long key) {
    size_t i = (size_t)((unsigned long long)key * 0x9E3779B97F4A7C15ull >> 20) & (m->cap - 1);
    while (m->used[i] && m->keys[i] != key) i = (i + 1) & (m->cap - 1);
    return i;
}

static void map_add(Map *m, long long key, long long n);

static void grow(Map *m) {
    Map bigger;
    map_init(&bigger, m->cap * 2);
    for (size_t i = 0; i < m->cap; i++)
        if (m->used[i]) map_add(&bigger, m->keys[i], m->vals[i]);
    free(m->keys);
    free(m->vals);
    free(m->used);
    *m = bigger;
}

static void map_add(Map *m, long long key, long long n) {
    size_t i = slot(m, key);
    if (m->used[i]) {
        m->vals[i] += n;
        return;
    }
    if ((m->len + 1) * 4 > m->cap * 3) {
        grow(m);
        i = slot(m, key);
    }
    m->used[i] = 1;
    m->keys[i] = key;
    m->vals[i] = n;
    m->len++;
}

static int is_prime(long long v) {
    if (v < 2) return 0;
    if (v % 2 == 0) return v == 2;
    for (long long d = 3; d * d <= v; d += 2)
        if (v % d == 0) return 0;
    return 1;
}

typedef struct {
    long long lo, hi;
    Map counts;
} Job;

static void *work(void *arg) {
    Job *job = arg;
    map_init(&job->counts, 16);
    for (long long i = job->lo; i < job->hi; i++) {
        long long x = (i + 1) * 2654435761LL % 4294967291LL;
        if (is_prime(x % 100000000)) map_add(&job->counts, x % BUCKETS, 1);
    }
    return NULL;
}

static int cmp(const void *a, const void *b) {
    long long x = *(const long long *)a, y = *(const long long *)b;
    return (x > y) - (x < y);
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    Job jobs[WORKERS];
    pthread_t threads[WORKERS];
    for (int w = 0; w < WORKERS; w++) {
        jobs[w].lo = w * size / WORKERS;
        jobs[w].hi = (w + 1) * size / WORKERS;
        pthread_create(&threads[w], NULL, work, &jobs[w]);
    }
    Map merged;
    map_init(&merged, 16);
    for (int w = 0; w < WORKERS; w++) {
        pthread_join(threads[w], NULL);
        Map *m = &jobs[w].counts;
        for (size_t i = 0; i < m->cap; i++)
            if (m->used[i]) map_add(&merged, m->keys[i], m->vals[i]);
    }
    long long primes = 0, best = 0, check = 0;
    long long *keys = malloc((merged.len + 1) * sizeof(long long));
    size_t k = 0;
    for (size_t i = 0; i < merged.cap; i++) {
        if (!merged.used[i]) continue;
        primes += merged.vals[i];
        if (merged.vals[i] > best) best = merged.vals[i];
        keys[k++] = merged.keys[i];
    }
    qsort(keys, k, sizeof(long long), cmp);
    for (size_t i = 0; i < k; i++)
        check = (check * 31 + keys[i] * merged.vals[slot(&merged, keys[i])]) % 1000000007;
    printf("%zu %lld %lld %lld\n", merged.len, primes, best, check);
    return 0;
}
