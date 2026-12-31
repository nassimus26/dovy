// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// pipeline in C# at its best: the same steps in one loop over an array, without
// LINQ's calls.

using System;

static class Program {
    static long Pass(long[] xs, long round) {
        long r = 0;
        foreach (long x in xs) {
            long v = x * round + 1;
            if (v % 2 == 0) r = (r + v / 2) % 1000000007;
        }
        return r;
    }

    static void Main(string[] args) {
        int size = args.Length > 0 ? int.Parse(args[0]) : 1000;
        long x = 1;
        var xs = new long[size];
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            xs[i] = x % 100000;
        }
        long result = 0;
        for (long round = 1; round <= 10; round++) result = (result + Pass(xs, round)) % 1000000007;
        Console.WriteLine(result);
    }
}
