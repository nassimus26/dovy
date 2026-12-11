// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product of two vectors of signed bytes in C#, summed in 32
// bits as main.dovy's lanes are.

using System;

static class Program {
    static long Dot(sbyte[] a, sbyte[] b) {
        int sum = 0;
        for (int i = 0; i < a.Length; i++) sum += a[i] * b[i];
        return sum;
    }

    static void Main(string[] args) {
        int n = args.Length > 0 ? int.Parse(args[0]) : 1000;
        sbyte[] a = new sbyte[n], b = new sbyte[n];
        for (int i = 0; i < n; i++) {
            a[i] = (sbyte)(i % 251 - 125);
            b[i] = (sbyte)(i % 241 - 120);
        }
        long total = 0;
        for (int k = 0; k < 1000; k++) total += Dot(a, b);
        Console.WriteLine(total);
    }
}
