// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// spawn in C: each task a coroutine of its own (ucontext), with a stack
// allocated for it, run to its end and freed. C has no lightweight tasks
// in its standard library; this is the mechanism they are made of.

// macOS declares the ucontext functions only for X/Open programs.
#if defined(__APPLE__)
#define _XOPEN_SOURCE 600
#endif
#include <stdio.h>
#include <stdlib.h>
#include <ucontext.h>

#define STACK (16 * 1024)

static ucontext_t main_ctx;
static long long result;

static void task(int k) { result = k % 7; }

int main(int argc, char **argv) {
    long long size = argc > 1 ? atoll(argv[1]) : 1000;
    long long sum = 0;
    for (long long done = 0; done < size; done += 1000) {
        long long n = size - done < 1000 ? size - done : 1000;
        ucontext_t ctx[1000];
        char *stacks[1000];
        for (long long i = 0; i < n; i++) {
            stacks[i] = malloc(STACK);
            getcontext(&ctx[i]);
            ctx[i].uc_stack.ss_sp = stacks[i];
            ctx[i].uc_stack.ss_size = STACK;
            ctx[i].uc_link = &main_ctx;
            makecontext(&ctx[i], (void (*)(void))task, 1, (int)(done + i));
        }
        for (long long i = 0; i < n; i++) {
            swapcontext(&main_ctx, &ctx[i]);
            sum += result;
            free(stacks[i]);
        }
    }
    printf("%lld\n", sum);
    return 0;
}
