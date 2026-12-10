// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// channels in C: four threads joined by bounded queues guarded by a
// mutex and two condition variables.

#include <stdio.h>
#include <stdlib.h>

#ifdef _WIN32
// The same primitives on Windows: a critical section, condition
// variables and threads.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
typedef CRITICAL_SECTION pthread_mutex_t;
typedef CONDITION_VARIABLE pthread_cond_t;
typedef HANDLE pthread_t;
#define pthread_mutex_init(m, a) InitializeCriticalSection(m)
#define pthread_mutex_lock(m) EnterCriticalSection(m)
#define pthread_mutex_unlock(m) LeaveCriticalSection(m)
#define pthread_cond_init(c, a) InitializeConditionVariable(c)
#define pthread_cond_wait(c, m) SleepConditionVariableCS(c, m, INFINITE)
#define pthread_cond_signal(c) WakeConditionVariable(c)
#define pthread_cond_broadcast(c) WakeAllConditionVariable(c)
typedef struct { void *(*run)(void *); void *arg; } thread_start;
static DWORD WINAPI thread_main(LPVOID p) {
    thread_start s = *(thread_start *)p;
    free(p);
    s.run(s.arg);
    return 0;
}
static int pthread_create(pthread_t *t, void *attr, void *(*run)(void *), void *arg) {
    (void)attr;
    thread_start *s = malloc(sizeof *s);
    s->run = run, s->arg = arg;
    *t = CreateThread(NULL, 0, thread_main, s, 0, NULL);
    return *t == NULL;
}
static int pthread_join(pthread_t t, void **result) {
    (void)result;
    WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    return 0;
}
#else
#include <pthread.h>
#endif

#define CAP 64
typedef struct {
    long long buf[CAP];
    int head, len, closed;
    pthread_mutex_t lock;
    pthread_cond_t not_empty, not_full;
} chan;

static void chan_init(chan *c) {
    c->head = c->len = c->closed = 0;
    pthread_mutex_init(&c->lock, NULL);
    pthread_cond_init(&c->not_empty, NULL);
    pthread_cond_init(&c->not_full, NULL);
}

static void send(chan *c, long long v) {
    pthread_mutex_lock(&c->lock);
    while (c->len == CAP) pthread_cond_wait(&c->not_full, &c->lock);
    c->buf[(c->head + c->len++) % CAP] = v;
    pthread_cond_signal(&c->not_empty);
    pthread_mutex_unlock(&c->lock);
}

static void close_chan(chan *c) {
    pthread_mutex_lock(&c->lock);
    c->closed = 1;
    pthread_cond_broadcast(&c->not_empty);
    pthread_mutex_unlock(&c->lock);
}

static int recv(chan *c, long long *v) {
    pthread_mutex_lock(&c->lock);
    while (c->len == 0 && !c->closed) pthread_cond_wait(&c->not_empty, &c->lock);
    if (c->len == 0) {
        pthread_mutex_unlock(&c->lock);
        return 0;
    }
    *v = c->buf[c->head];
    c->head = (c->head + 1) % CAP, c->len--;
    pthread_cond_signal(&c->not_full);
    pthread_mutex_unlock(&c->lock);
    return 1;
}

static chan chans[5];
static long long size;

static void *stage(void *arg) {
    long long i = (long long)arg, v;
    while (recv(&chans[i], &v)) send(&chans[i + 1], v + 1);
    close_chan(&chans[i + 1]);
    return NULL;
}

static void *produce(void *arg) {
    (void)arg;
    for (long long i = 0; i < size; i++) send(&chans[0], i);
    close_chan(&chans[0]);
    return NULL;
}

int main(int argc, char **argv) {
    size = argc > 1 ? atoll(argv[1]) : 1000;
    for (int i = 0; i < 5; i++) chan_init(&chans[i]);
    pthread_t t[5];
    for (long long i = 0; i < 4; i++) pthread_create(&t[i], NULL, stage, (void *)i);
    pthread_create(&t[4], NULL, produce, NULL);
    long long sum = 0, v;
    while (recv(&chans[4], &v)) sum += v;
    for (int i = 0; i < 5; i++) pthread_join(t[i], NULL);
    printf("%lld\n", sum);
    return 0;
}
