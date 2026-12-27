/* A header for run/c_callback_lock.dovy: C code that calls back while it
   holds a lock of its own. */

typedef int (*Step)(int);

static inline int *lockWord(void) { static int word; return &word; }

static inline int underLock(Step f, int x) {
    while (__sync_lock_test_and_set(lockWord(), 1)) { }
    int r = f(x);
    __sync_lock_release(lockWord());
    return r;
}
