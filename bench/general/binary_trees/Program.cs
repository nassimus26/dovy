// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// binary-trees in C#, written as main.dovy is: nodes on the garbage-
// collected heap.

using System;

sealed class Node(Node left, Node right) {
    public readonly Node Left = left, Right = right;
}

static class Program {
    static Node Make(int depth) => depth == 0 ? new Node(null, null) : new Node(Make(depth - 1), Make(depth - 1));

    static long Check(Node node) {
        long n = 1;
        if (node.Left != null) n += Check(node.Left);
        if (node.Right != null) n += Check(node.Right);
        return n;
    }

    static void Main(string[] args) {
        int size = args.Length > 0 ? int.Parse(args[0]) : 10;
        int maxDepth = Math.Max(size, 6);
        Console.WriteLine($"stretch tree of depth {maxDepth + 1}\t check: {Check(Make(maxDepth + 1))}");
        Node longLived = Make(maxDepth);
        for (int depth = 4; depth <= maxDepth; depth += 2) {
            long iterations = 1L << (maxDepth - depth + 4);
            long total = 0;
            for (long i = 0; i < iterations; i++) total += Check(Make(depth));
            Console.WriteLine($"{iterations}\t trees of depth {depth}\t check: {total}");
        }
        Console.WriteLine($"long lived tree of depth {maxDepth}\t check: {Check(longLived)}");
    }
}
