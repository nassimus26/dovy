// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// tasks in plain C, the reference for main.dovy. C has no lightweight
// tasks, so the SIZE jobs go to a pool of one thread per core, which take
// the next job number from an atomic counter, compute the Collatz length
// of its number and send it on a bounded channel of 1024 (a mutex and two
// condition variables), while the main thread receives every result.

#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

#define CAP 1024

static long long buf[CAP];
static int head, len;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t not_empty = PTHREAD_COND_INITIALIZER, not_full = PTHREAD_COND_INITIALIZER;
static atomic_llong next_job;
static long long size;

static void send(long long v) {
    pthread_mutex_lock(&lock);
    while (len == CAP) pthread_cond_wait(&not_full, &lock);
    buf[(head + len++) % CAP] = v;
    pthread_cond_signal(&not_empty);
    pthread_mutex_unlock(&lock);
}

static long long recv(void) {
    pthread_mutex_lock(&lock);
    while (len == 0) pthread_cond_wait(&not_empty, &lock);
    long long v = buf[head];
    head = (head + 1) % CAP, len--;
    pthread_cond_signal(&not_full);
    pthread_mutex_unlock(&lock);
    return v;
}

static long long collatz(long long n) {
    long long steps = 0;
    while (n != 1) {
        n = n % 2 == 0 ? n / 2 : 3 * n + 1;
        steps++;
    }
    return steps;
}

static void *worker(void *arg) {
    (void)arg;
    for (;;) {
        long long i = atomic_fetch_add(&next_job, 1);
        if (i >= size) return NULL;
        send(collatz(i + 1));
    }
}

int main(int argc, char **argv) {
    size = argc > 1 ? atoll(argv[1]) : 1000;
    long cores = sysconf(_SC_NPROCESSORS_ONLN);
    if (cores < 1) cores = 1;
    pthread_t *threads = malloc(cores * sizeof(pthread_t));
    for (long t = 0; t < cores; t++) pthread_create(&threads[t], NULL, worker, NULL);
    long long total = 0, longest = 0;
    for (long long i = 0; i < size; i++) {
        long long steps = recv();
        total += steps;
        if (steps > longest) longest = steps;
    }
    for (long t = 0; t < cores; t++) pthread_join(threads[t], NULL);
    printf("%lld %lld\n", total, longest);
    return 0;
}
