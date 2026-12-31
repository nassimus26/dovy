// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// matmul in C# at its best: four turns of the middle loop at once, four
// columns at a time.

using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.Intrinsics;
using System.Runtime.Intrinsics.X86;

static class Program {
    // Four rows of `b` at a time, so that a row of `c` is read and written
    // once for the four.
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static void AddRows(int n, Span<double> c, ReadOnlySpan<double> x, ReadOnlySpan<double> b) {
        ref double to = ref MemoryMarshal.GetReference(c);
        ref double b0 = ref MemoryMarshal.GetReference(b);
        ref double b1 = ref Unsafe.Add(ref b0, n), b2 = ref Unsafe.Add(ref b0, 2 * n), b3 = ref Unsafe.Add(ref b0, 3 * n);
        var x0 = Vector256.Create(x[0]);
        var x1 = Vector256.Create(x[1]);
        var x2 = Vector256.Create(x[2]);
        var x3 = Vector256.Create(x[3]);
        nuint j = 0;
        for (; j + 4 <= (nuint)n; j += 4) {
            var v = Vector256.LoadUnsafe(ref to, j);
            v = Fma.MultiplyAdd(x0, Vector256.LoadUnsafe(ref b0, j), v);
            v = Fma.MultiplyAdd(x1, Vector256.LoadUnsafe(ref b1, j), v);
            v = Fma.MultiplyAdd(x2, Vector256.LoadUnsafe(ref b2, j), v);
            v = Fma.MultiplyAdd(x3, Vector256.LoadUnsafe(ref b3, j), v);
            v.StoreUnsafe(ref to, j);
        }
        for (int k = (int)j; k < n; k++) c[k] += x[0] * b[k] + x[1] * b[n + k] + x[2] * b[2 * n + k] + x[3] * b[3 * n + k];
    }

    static void Main(string[] args) {
        int n = args.Length > 0 ? int.Parse(args[0]) : 20;
        double[] a = new double[n * n], b = new double[n * n], c = new double[n * n];
        for (int i = 0; i < n * n; i++) {
            a[i] = i % 7 + 1;
            b[i] = i % 5 - 1;
        }
        for (int i = 0; i < n; i++) {
            int k = 0;
            for (; k + 4 <= n; k += 4) AddRows(n, c.AsSpan(i * n, n), a.AsSpan(i * n + k, 4), b.AsSpan(k * n, 4 * n));
            for (; k < n; k++) {
                double x = a[i * n + k];
                for (int j = 0; j < n; j++) {
                    c[i * n + j] = c[i * n + j] + x * b[k * n + j];
                }
            }
        }
        double sum = 0, trace = 0;
        foreach (double v in c) {
            sum += v;
        }
        for (int i = 0; i < n; i++) {
            trace += c[i * n + i];
        }
        Console.WriteLine($"{(long)sum} {(long)trace}");
    }
}
