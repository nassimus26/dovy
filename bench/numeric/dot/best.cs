// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dot in C# at its best: four vectors of sums, multiplied and added in one
// step.

using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.Intrinsics;
using System.Runtime.Intrinsics.X86;

static class Program {
    const int Lanes = 4;

    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static double Dot(double[] left, double[] right) {
        ref double a = ref MemoryMarshal.GetArrayDataReference(left);
        ref double b = ref MemoryMarshal.GetArrayDataReference(right);
        Vector256<double> s0 = default, s1 = default, s2 = default, s3 = default;
        nuint n = (nuint)Math.Min(left.Length, right.Length), i = 0;
        for (; i + 4 * Lanes <= n; i += 4 * Lanes) {
            s0 = Fma.MultiplyAdd(Vector256.LoadUnsafe(ref a, i), Vector256.LoadUnsafe(ref b, i), s0);
            s1 = Fma.MultiplyAdd(Vector256.LoadUnsafe(ref a, i + Lanes), Vector256.LoadUnsafe(ref b, i + Lanes), s1);
            s2 = Fma.MultiplyAdd(Vector256.LoadUnsafe(ref a, i + 2 * Lanes), Vector256.LoadUnsafe(ref b, i + 2 * Lanes), s2);
            s3 = Fma.MultiplyAdd(Vector256.LoadUnsafe(ref a, i + 3 * Lanes), Vector256.LoadUnsafe(ref b, i + 3 * Lanes), s3);
        }
        double sum = Vector256.Sum((s0 + s1) + (s2 + s3));
        for (; i < n; i++) sum += left[i] * right[i];
        return sum;
    }

    static void Main(string[] args) {
        int n = args.Length > 0 ? int.Parse(args[0]) : 1000;
        double[] a = new double[n], b = new double[n];
        for (int i = 0; i < n; i++) {
            a[i] = (double)(i % 7) * 0.5f;
            b[i] = (double)(i % 5) * 0.25f;
        }
        double total = 0;
        for (int k = 0; k < 200; k++) total += Dot(a, b);
        Console.WriteLine(total);
    }
}
