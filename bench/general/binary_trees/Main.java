// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// binary-trees in Java, written as main.dovy is: nodes on the garbage-
// collected heap.

public class Main {
    record Node(Node left, Node right) {}

    static Node make(int depth) {
        return depth == 0 ? new Node(null, null) : new Node(make(depth - 1), make(depth - 1));
    }

    static long check(Node node) {
        long n = 1;
        if (node.left() != null) n += check(node.left());
        if (node.right() != null) n += check(node.right());
        return n;
    }

    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 10;
        int maxDepth = Math.max(size, 6);
        System.out.println("stretch tree of depth " + (maxDepth + 1) + "\t check: " + check(make(maxDepth + 1)));
        Node longLived = make(maxDepth);
        for (int depth = 4; depth <= maxDepth; depth += 2) {
            long iterations = 1L << (maxDepth - depth + 4);
            long total = 0;
            for (long i = 0; i < iterations; i++) total += check(make(depth));
            System.out.println(iterations + "\t trees of depth " + depth + "\t check: " + total);
        }
        System.out.println("long lived tree of depth " + maxDepth + "\t check: " + check(longLived));
    }
}
