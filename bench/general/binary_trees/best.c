// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// binary-trees in C at its best: each tree made in an arena, a block that
// grows by bumping a pointer and is let go all at once.

#include <stdio.h>
#include <stdlib.h>

// A child is the place of its node in the block, 0 for none: the root, at 0,
// is nobody's child.
struct node { unsigned left, right; };
typedef struct { struct node *nodes; long long used; } arena;

static arena arena_for(int depth) { return (arena){malloc((2LL << depth) * sizeof(struct node)), 0}; }

static unsigned make(arena *a, int depth) {
    unsigned at = a->used++;
    struct node *n = &a->nodes[at];
    if (depth == 0) {
        n->left = n->right = 0;
    } else {
        n->left = make(a, depth - 1);
        n->right = make(a, depth - 1);
    }
    return at;
}

static long long check(const struct node *nodes, unsigned at) {
    long long c = 1;
    if (nodes[at].left) c += check(nodes, nodes[at].left);
    if (nodes[at].right) c += check(nodes, nodes[at].right);
    return c;
}

int main(int argc, char **argv) {
    int max_depth = argc > 1 ? atoi(argv[1]) : 10;
    if (max_depth < 6) max_depth = 6;
    arena pool = arena_for(max_depth + 1);
    printf("stretch tree of depth %d\t check: %lld\n", max_depth + 1, check(pool.nodes, make(&pool, max_depth + 1)));
    arena long_pool = arena_for(max_depth);
    unsigned long_lived = make(&long_pool, max_depth);
    for (int depth = 4; depth <= max_depth; depth += 2) {
        long long iterations = 1LL << (max_depth - depth + 4), total = 0;
        for (long long i = 0; i < iterations; i++) {
            pool.used = 0;
            total += check(pool.nodes, make(&pool, depth));
        }
        printf("%lld\t trees of depth %d\t check: %lld\n", iterations, depth, total);
    }
    printf("long lived tree of depth %d\t check: %lld\n", max_depth, check(long_pool.nodes, long_lived));
    return 0;
}
