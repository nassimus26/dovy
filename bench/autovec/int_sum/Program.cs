// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The sum of an array of long, 500 times over, in C#: four vectors of sums at a
// time, then the tail (the JIT makes no vectors of plain loops). Additions wrap.

using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.Intrinsics;

static class Program {
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static long Total(long[] xs) {
        ref long first = ref MemoryMarshal.GetArrayDataReference(xs);
        Vector256<long> s0 = default, s1 = default, s2 = default, s3 = default;
        int i = 0;
        for (; i + 16 <= xs.Length; i += 16) {
            s0 += Vector256.LoadUnsafe(ref first, (nuint)i);
            s1 += Vector256.LoadUnsafe(ref first, (nuint)i + 4);
            s2 += Vector256.LoadUnsafe(ref first, (nuint)i + 8);
            s3 += Vector256.LoadUnsafe(ref first, (nuint)i + 12);
        }
        long sum = Vector256.Sum(s0 + s1 + s2 + s3);
        for (; i < xs.Length; i++) sum += xs[i];
        return sum;
    }

    static void Main(string[] args) {
        int n = args.Length > 0 ? int.Parse(args[0]) : 1000;
        var xs = new long[n];
        for (int i = 0; i < n; i++) xs[i] = i % 1000 - 500;
        long all = 0;
        for (int k = 0; k < 500; k++) all += Total(xs) + k;
        Console.WriteLine(all);
    }
}
