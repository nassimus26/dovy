/* A header for run/c_replacement_carrier.dovy: C code that keeps its thread
   until Dovy code runs on another one. */

typedef int (*Step)(int);

typedef struct { Step f; int x; int r; } StepCall;

#ifdef _WIN32
__declspec(dllimport) void *__stdcall CreateThread(void *, unsigned long long, unsigned long(__stdcall *)(void *), void *, unsigned long, unsigned long *);
__declspec(dllimport) unsigned long __stdcall WaitForSingleObject(void *, unsigned long);
__declspec(dllimport) int __stdcall CloseHandle(void *);
__declspec(dllimport) void __stdcall Sleep(unsigned long);

static unsigned long __stdcall stepMain(void *p) {
    StepCall *c = (StepCall *)p;
    c->r = c->f(c->x);
    return 0;
}

/* `f(x)`, called by a thread of C's while this one waits for it. */
static inline int apart(Step f, int x) {
    StepCall c = {f, x, 0};
    void *t = CreateThread(0, 0, stepMain, &c, 0, 0);
    if (!t) return -1;
    WaitForSingleObject(t, 0xFFFFFFFFul);
    CloseHandle(t);
    return c.r;
}

static inline void napMs(void) { Sleep(1); }
#else
#include <pthread.h>
#include <unistd.h>

static void *stepMain(void *p) {
    StepCall *c = (StepCall *)p;
    c->r = c->f(c->x);
    return 0;
}

/* `f(x)`, called by a thread of C's while this one waits for it. */
static inline int apart(Step f, int x) {
    StepCall c = {f, x, 0};
    pthread_t t;
    if (pthread_create(&t, 0, stepMain, &c)) return -1;
    pthread_join(t, 0);
    return c.r;
}

static inline void napMs(void) { usleep(1000); }
#endif

static inline int *flagWord(void) { static int word; return &word; }

/* Waits, on this thread, until another raised the flag. */
static inline int awaitFlag(void) {
    while (!__atomic_load_n(flagWord(), __ATOMIC_SEQ_CST)) napMs();
    return 1;
}
static inline void raiseFlag(void) { __atomic_store_n(flagWord(), 1, __ATOMIC_SEQ_CST); }

static inline int *heldWord(void) { static int word; return &word; }

/* `f(x)`, with a lock of C's held meanwhile. */
static inline int underLock(Step f, int x) {
    while (__sync_lock_test_and_set(heldWord(), 1)) napMs();
    int r = f(x);
    __sync_lock_release(heldWord());
    return r;
}

/* A value of this thread's own. */
static inline long long threadMark(void) {
    static __thread char mark;
    return (long long)(__SIZE_TYPE__)&mark;
}

/* 1 when `f`, called here, ran and came back on this thread. */
static inline int staysFor(Step f, int x) {
    long long before = threadMark();
    return f(x) == 1 && threadMark() == before;
}
