// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// switch in C: two coroutines (ucontext) handing a number to each other
// SIZE times, each hand-over a swap from one to the other.

// macOS declares the ucontext functions only for X/Open programs.
#if defined(__APPLE__)
#define _XOPEN_SOURCE 600
#endif
#include <stdio.h>
#include <stdlib.h>
#include <ucontext.h>

static ucontext_t main_ctx, other_ctx;
static long long slot;

static void other(void) {
    for (;;) {
        slot = slot + 1;
        swapcontext(&other_ctx, &main_ctx);
    }
}

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    static char stack[64 * 1024];
    getcontext(&other_ctx);
    other_ctx.uc_stack.ss_sp = stack;
    other_ctx.uc_stack.ss_size = sizeof stack;
    other_ctx.uc_link = &main_ctx;
    makecontext(&other_ctx, other, 0);
    long long x = 0;
    for (long long i = 0; i < size; i++) {
        slot = x;
        swapcontext(&main_ctx, &other_ctx);
        x = slot % 1000003;
    }
    printf("%lld\n", x);
    return 0;
}
