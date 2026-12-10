// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// binary-trees in plain C with malloc and free, the reference for
// main.dovy.

#include <stdio.h>
#include <stdlib.h>

struct node { struct node *left, *right; };

static struct node *make(int depth) {
    struct node *n = malloc(sizeof *n);
    if (depth == 0) {
        n->left = n->right = NULL;
    } else {
        n->left = make(depth - 1);
        n->right = make(depth - 1);
    }
    return n;
}

static long long check(const struct node *n) {
    long long c = 1;
    if (n->left) c += check(n->left);
    if (n->right) c += check(n->right);
    return c;
}

static void release(struct node *n) {
    if (n->left) release(n->left);
    if (n->right) release(n->right);
    free(n);
}

int main(int argc, char **argv) {
    int max_depth = argc > 1 ? atoi(argv[1]) : 10;
    if (max_depth < 6) max_depth = 6;
    struct node *stretch = make(max_depth + 1);
    printf("stretch tree of depth %d\t check: %lld\n", max_depth + 1, check(stretch));
    release(stretch);
    struct node *long_lived = make(max_depth);
    for (int depth = 4; depth <= max_depth; depth += 2) {
        long long iterations = 1LL << (max_depth - depth + 4), total = 0;
        for (long long i = 0; i < iterations; i++) {
            struct node *t = make(depth);
            total += check(t);
            release(t);
        }
        printf("%lld\t trees of depth %d\t check: %lld\n", iterations, depth, total);
    }
    printf("long lived tree of depth %d\t check: %lld\n", max_depth, check(long_lived));
    return 0;
}
