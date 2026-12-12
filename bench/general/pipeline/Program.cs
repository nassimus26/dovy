// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// pipeline in C#, written as main.dovy is, with LINQ.

using System;
using System.Collections.Generic;
using System.Linq;

static class Program {
    static void Main(string[] args) {
        int size = args.Length > 0 ? int.Parse(args[0]) : 1000;
        long x = 1;
        var xs = new List<long>(size);
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            xs.Add(x % 100000);
        }
        long result = 0;
        for (long round = 1; round <= 10; round++) {
            long k = round;
            long r = xs.Select(v => v * k + 1).Where(v => v % 2 == 0).Select(v => v / 2)
                .Aggregate(0L, (a, b) => (a + b) % 1000000007);
            result = (result + r) % 1000000007;
        }
        Console.WriteLine(result);
    }
}
