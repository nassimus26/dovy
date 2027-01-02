/* A header for run/own_thread.dovy: which thread runs. */

static inline void *threadMark(void) { static _Thread_local char mark; return &mark; }
