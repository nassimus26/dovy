// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// y = a * x + y over float, 200 times over, in C#: eight lanes at a time, then
// the tail (the JIT makes no vectors of plain loops).

using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.Intrinsics;

static class Program {
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static void Saxpy(float a, float[] x, float[] y) {
        ref float xs = ref MemoryMarshal.GetArrayDataReference(x);
        ref float ys = ref MemoryMarshal.GetArrayDataReference(y);
        var factor = Vector256.Create(a);
        int n = Math.Min(x.Length, y.Length), i = 0;
        for (; i + 8 <= n; i += 8) {
            var sum = factor * Vector256.LoadUnsafe(ref xs, (nuint)i) + Vector256.LoadUnsafe(ref ys, (nuint)i);
            sum.StoreUnsafe(ref ys, (nuint)i);
        }
        for (; i < n; i++) y[i] = a * x[i] + y[i];
    }

    static void Main(string[] args) {
        int n = args.Length > 0 ? int.Parse(args[0]) : 1000;
        float[] x = new float[n], y = new float[n];
        for (int i = 0; i < n; i++) {
            x[i] = (float)(i % 13) * 0.25f;
            y[i] = (float)(i % 7);
        }
        for (int k = 0; k < 200; k++) Saxpy(k % 2 == 0 ? 0.5f : -0.5f, x, y);
        double sum = 0;
        foreach (float v in y) sum += v;
        Console.WriteLine(sum);
    }
}
