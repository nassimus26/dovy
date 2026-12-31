// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The sum of an array of long, 500 times over, in Java: a plain loop, which
// the JIT compiles to vectors. Java's additions wrap.

public class Main {
    static long total(long[] xs) {
        long sum = 0;
        for (int i = 0; i < xs.length; i++) sum += xs[i];
        return sum;
    }

    public static void main(String[] args) {
        int n = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        long[] xs = new long[n];
        for (int i = 0; i < n; i++) xs[i] = i % 1000 - 500;
        long all = 0;
        for (int k = 0; k < 500; k++) all += total(xs) + k;
        System.out.println(all);
    }
}
