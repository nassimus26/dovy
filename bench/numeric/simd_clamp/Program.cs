// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Clamping an array of float between two bounds, 200 times over, in C#: eight
// lanes at a time, then the tail (the JIT makes no vectors of plain loops).

using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.Intrinsics;

static class Program {
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static void ClampAll(float[] xs, float lo, float hi) {
        ref float first = ref MemoryMarshal.GetArrayDataReference(xs);
        Vector256<float> low = Vector256.Create(lo), high = Vector256.Create(hi);
        int i = 0;
        for (; i + 8 <= xs.Length; i += 8) {
            var v = Vector256.LoadUnsafe(ref first, (nuint)i);
            Vector256.MinNative(Vector256.MaxNative(v, low), high).StoreUnsafe(ref first, (nuint)i);
        }
        for (; i < xs.Length; i++) xs[i] = Math.Clamp(xs[i], lo, hi);
    }

    static void Main(string[] args) {
        int n = args.Length > 0 ? int.Parse(args[0]) : 1000;
        var xs = new float[n];
        for (int i = 0; i < n; i++) xs[i] = (float)(i % 23) - 11.0f;
        double total = 0;
        for (int k = 0; k < 200; k++) {
            float bound = 10 - k % 10;
            ClampAll(xs, -bound, bound);
            total += xs[k % n];
        }
        double sum = 0;
        foreach (float x in xs) sum += x;
        Console.WriteLine(total);
        Console.WriteLine(sum);
    }
}
