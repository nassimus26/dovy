// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The GPU's threads for the harnesses of kernels that use the block's
// shared memory and barrier: each block's threads run at once, one POSIX
// thread each, so that `dovy_barrier` is a real barrier.
#include <pthread.h>
#include <stdio.h>

static _Thread_local int dovy_regs[4][3]; /* tid, ctaid, ntid, nctaid, by axis */
#define REG(name, i, axis, a) int dovy_sreg_##name##_##axis(void) { return dovy_regs[i][a]; }
REG(tid, 0, x, 0) REG(tid, 0, y, 1) REG(tid, 0, z, 2)
REG(ctaid, 1, x, 0) REG(ctaid, 1, y, 1) REG(ctaid, 1, z, 2)
REG(ntid, 2, x, 0) REG(ntid, 2, y, 1) REG(ntid, 2, z, 2)
REG(nctaid, 3, x, 0) REG(nctaid, 3, y, 1) REG(nctaid, 3, z, 2)

#ifdef __APPLE__
/* macOS has no POSIX barriers. */
typedef struct { pthread_mutex_t lock; pthread_cond_t all; int of, here, round; } pthread_barrier_t;
static int pthread_barrier_init(pthread_barrier_t *b, void *attr, unsigned of) {
    (void)attr;
    b->of = (int)of; b->here = 0; b->round = 0;
    pthread_mutex_init(&b->lock, NULL);
    return pthread_cond_init(&b->all, NULL);
}
static int pthread_barrier_wait(pthread_barrier_t *b) {
    pthread_mutex_lock(&b->lock);
    int round = b->round;
    if (++b->here == b->of) {
        b->here = 0; b->round++;
        pthread_cond_broadcast(&b->all);
    } else while (round == b->round) pthread_cond_wait(&b->all, &b->lock);
    return pthread_mutex_unlock(&b->lock);
}
static int pthread_barrier_destroy(pthread_barrier_t *b) {
    pthread_cond_destroy(&b->all);
    return pthread_mutex_destroy(&b->lock);
}
#endif
static pthread_barrier_t barrier;
void dovy_barrier(void) { pthread_barrier_wait(&barrier); }

typedef void (*Call)(void);
struct Run { int t, b, bl, nb; Call call; };
static void *one(void *p) {
    struct Run *r = p;
    for (int a = 0; a < 3; a++) { dovy_regs[0][a] = 0; dovy_regs[1][a] = 0; dovy_regs[2][a] = 1; dovy_regs[3][a] = 1; }
    dovy_regs[0][0] = r->t; dovy_regs[1][0] = r->b; dovy_regs[2][0] = r->bl; dovy_regs[3][0] = r->nb;
    r->call();
    return NULL;
}

/* Runs `call` for `threads` threads in blocks of `bl`, a block at a time. */
static void launch(int threads, int bl, Call call) {
    int nb = (threads + bl - 1) / bl;
    pthread_t ts[256];
    struct Run rs[256];
    pthread_barrier_init(&barrier, NULL, bl);
    for (int b = 0; b < nb; b++) {
        for (int t = 0; t < bl; t++) {
            rs[t] = (struct Run){t, b, bl, nb, call};
            pthread_create(&ts[t], NULL, one, &rs[t]);
        }
        for (int t = 0; t < bl; t++) pthread_join(ts[t], NULL);
    }
    pthread_barrier_destroy(&barrier);
}

