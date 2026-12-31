// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// binary-trees in C# at its best: the nodes of a tree are structs side by side
// in one array and name their children by position, so a tree is let go all at
// once and the collector has nothing to follow.

using System;

readonly struct Node(int left, int right) {
    public readonly int Left = left, Right = right;
}

sealed class Pool(int depth) {
    public readonly Node[] Nodes = new Node[2 << depth];
    public int Used;
}

static class Program {
    static int Make(Pool pool, int depth) {
        Node node = depth == 0 ? new Node(-1, -1) : new Node(Make(pool, depth - 1), Make(pool, depth - 1));
        pool.Nodes[pool.Used] = node;
        return pool.Used++;
    }

    static long Check(Node[] nodes, int at) {
        Node node = nodes[at];
        long n = 1;
        if (node.Left >= 0) n += Check(nodes, node.Left);
        if (node.Right >= 0) n += Check(nodes, node.Right);
        return n;
    }

    static long Tree(Pool pool, int depth) {
        pool.Used = 0;
        int root = Make(pool, depth);
        return Check(pool.Nodes, root);
    }

    static void Main(string[] args) {
        int size = args.Length > 0 ? int.Parse(args[0]) : 10;
        int maxDepth = Math.Max(size, 6);
        var pool = new Pool(maxDepth + 1);
        Console.WriteLine($"stretch tree of depth {maxDepth + 1}\t check: {Tree(pool, maxDepth + 1)}");
        var longPool = new Pool(maxDepth);
        int longLived = Make(longPool, maxDepth);
        for (int depth = 4; depth <= maxDepth; depth += 2) {
            long iterations = 1L << (maxDepth - depth + 4);
            long total = 0;
            for (long i = 0; i < iterations; i++) total += Tree(pool, depth);
            Console.WriteLine($"{iterations}\t trees of depth {depth}\t check: {total}");
        }
        Console.WriteLine($"long lived tree of depth {maxDepth}\t check: {Check(longPool.Nodes, longLived)}");
    }
}
