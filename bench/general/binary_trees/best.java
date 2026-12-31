// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// binary-trees in Java at its best: the nodes of a tree live side by side in
// one array, two places a node, and name their children by position, so a
// tree is let go all at once and the collector has nothing to follow.

class Main {
    // The children of node `i` are at 2 * i and 2 * i + 1; -1 is no child.
    static final class Pool {
        final int[] children;
        int used;
        Pool(int depth) { children = new int[4 << depth]; }
    }

    static int make(Pool pool, int depth) {
        int left = -1, right = -1;
        if (depth > 0) {
            left = make(pool, depth - 1);
            right = make(pool, depth - 1);
        }
        int at = pool.used++;
        pool.children[2 * at] = left;
        pool.children[2 * at + 1] = right;
        return at;
    }

    static long check(int[] children, int at) {
        long n = 1;
        int left = children[2 * at], right = children[2 * at + 1];
        if (left >= 0) n += check(children, left);
        if (right >= 0) n += check(children, right);
        return n;
    }

    static long tree(Pool pool, int depth) {
        pool.used = 0;
        int root = make(pool, depth);
        return check(pool.children, root);
    }

    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 10;
        int maxDepth = Math.max(size, 6);
        Pool pool = new Pool(maxDepth + 1);
        System.out.println("stretch tree of depth " + (maxDepth + 1) + "\t check: " + tree(pool, maxDepth + 1));
        Pool longPool = new Pool(maxDepth);
        int longLived = make(longPool, maxDepth);
        for (int depth = 4; depth <= maxDepth; depth += 2) {
            long iterations = 1L << (maxDepth - depth + 4);
            long total = 0;
            for (long i = 0; i < iterations; i++) total += tree(pool, depth);
            System.out.println(iterations + "\t trees of depth " + depth + "\t check: " + total);
        }
        System.out.println("long lived tree of depth " + maxDepth + "\t check: " + check(longPool.children, longLived));
    }
}
