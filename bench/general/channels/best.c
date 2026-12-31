// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// channels in C at its best: a thread for each stage, and between two of them
// a ring of 64 numbers without a lock, since one thread writes and one reads.
// Each side keeps the other's last known position and looks at the shared one
// only when the ring seems full or empty; it then sleeps in the kernel until
// the other side has moved. A writer is woken when half of the ring is free, so
// that it doesn't go back to sleep after one number.

#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <pthread.h>

#define CAP 64
#define SPINS 200

#if defined(__linux__)
#include <linux/futex.h>
#include <sys/syscall.h>
#include <unistd.h>
static void sleep_while(_Atomic unsigned *at, unsigned seen) { syscall(SYS_futex, at, FUTEX_WAIT_PRIVATE, seen, NULL, NULL, 0); }
static void wake(_Atomic unsigned *at) { syscall(SYS_futex, at, FUTEX_WAKE_PRIVATE, 1, NULL, NULL, 0); }
#else
#include <sched.h>
static void sleep_while(_Atomic unsigned *at, unsigned seen) { (void)at, (void)seen; sched_yield(); }
static void wake(_Atomic unsigned *at) { (void)at; }
#endif

typedef struct {
    // The writer's side: its position, whether the reader sleeps on it, and
    // what it last saw of the reader.
    _Alignas(64) _Atomic unsigned tail;
    unsigned head_seen;
    _Atomic int writer_sleeps;
    // The reader's side.
    _Alignas(64) _Atomic unsigned head;
    unsigned tail_seen;
    _Atomic int reader_sleeps;
    _Alignas(64) long long buf[CAP];
} chan;

static const long long END = -1;

// Waits until `at` is no longer `seen`, and returns its new value.
static unsigned moved(_Atomic unsigned *at, unsigned seen, _Atomic int *sleeps) {
    unsigned v;
    for (int i = 0; i < SPINS; i++) {
        if ((v = atomic_load_explicit(at, memory_order_acquire)) != seen) return v;
        __builtin_ia32_pause();
    }
    atomic_store(sleeps, 1);
    while ((v = atomic_load(at)) == seen) sleep_while(at, seen);
    atomic_store_explicit(sleeps, 0, memory_order_relaxed);
    return v;
}

static inline void send(chan *c, long long v) {
    unsigned t = atomic_load_explicit(&c->tail, memory_order_relaxed);
    if (t - c->head_seen == CAP) c->head_seen = moved(&c->head, t - CAP, &c->writer_sleeps);
    c->buf[t % CAP] = v;
    atomic_store(&c->tail, t + 1);
    if (atomic_load(&c->reader_sleeps)) wake(&c->tail);
}

static inline long long recv(chan *c) {
    unsigned h = atomic_load_explicit(&c->head, memory_order_relaxed);
    if (h == c->tail_seen) c->tail_seen = moved(&c->tail, h, &c->reader_sleeps);
    long long v = c->buf[h % CAP];
    atomic_store(&c->head, h + 1);
    if (c->tail_seen - (h + 1) <= CAP / 2 && atomic_load(&c->writer_sleeps)) wake(&c->head);
    return v;
}

static chan chans[5];
static long long size;

static void *stage(void *arg) {
    chan *in = arg;
    for (long long v; (v = recv(in)) != END;) send(in + 1, v + 1);
    send(in + 1, END);
    return NULL;
}

static void *produce(void *arg) {
    chan *out = arg;
    for (long long i = 0; i < size; i++) send(out, i);
    send(out, END);
    return NULL;
}

int main(int argc, char **argv) {
    size = argc > 1 ? atoll(argv[1]) : 1000;
    pthread_t t[5];
    for (int i = 0; i < 4; i++) pthread_create(&t[i], NULL, stage, &chans[i]);
    pthread_create(&t[4], NULL, produce, &chans[0]);
    long long sum = 0;
    for (long long v; (v = recv(&chans[4])) != END;) sum += v;
    for (int i = 0; i < 5; i++) pthread_join(t[i], NULL);
    printf("%lld\n", sum);
    return 0;
}
