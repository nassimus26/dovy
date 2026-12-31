// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// spectral-norm in C# at its best: four columns of a row at a time.

using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.Intrinsics;

static class Program {
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static void Times(double[] v, double[] result) {
        ref double from = ref MemoryMarshal.GetArrayDataReference(v);
        var one = Vector256.Create(1.0);
        var half = Vector256.Create(0.5);
        var four = Vector256.Create(4.0);
        for (int i = 0; i < v.Length; i++) {
            var row = Vector256.Create((double)i);
            var column = Vector256.Create(0.0, 1.0, 2.0, 3.0);
            var sum = Vector256<double>.Zero;
            int j = 0;
            for (; j + 4 <= v.Length; j += 4) {
                var d = row + column;
                var a = d * (d + one) * half + row + one;
                sum += Vector256.LoadUnsafe(ref from, (nuint)j) / a;
                column += four;
            }
            double total = Vector256.Sum(sum);
            for (; j < v.Length; j++) total += v[j] / (((long)i + j) * ((long)i + j + 1) / 2 + i + 1);
            result[i] = total;
        }
    }

    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static void TimesTransposed(double[] v, double[] result) {
        ref double from = ref MemoryMarshal.GetArrayDataReference(v);
        var one = Vector256.Create(1.0);
        var half = Vector256.Create(0.5);
        var four = Vector256.Create(4.0);
        for (int i = 0; i < v.Length; i++) {
            var row = Vector256.Create((double)i);
            var column = Vector256.Create(0.0, 1.0, 2.0, 3.0);
            var sum = Vector256<double>.Zero;
            int j = 0;
            for (; j + 4 <= v.Length; j += 4) {
                var d = row + column;
                var a = d * (d + one) * half + column + one;
                sum += Vector256.LoadUnsafe(ref from, (nuint)j) / a;
                column += four;
            }
            double total = Vector256.Sum(sum);
            for (; j < v.Length; j++) total += v[j] / (((long)i + j) * ((long)i + j + 1) / 2 + j + 1);
            result[i] = total;
        }
    }

    static void TimesAtA(double[] v, double[] result, double[] tmp) {
        Times(v, tmp);
        TimesTransposed(tmp, result);
    }

    static void Main(string[] args) {
        int n = args.Length > 0 ? int.Parse(args[0]) : 100;
        double[] u = new double[n], v = new double[n], tmp = new double[n];
        Array.Fill(u, 1.0);
        for (int k = 0; k < 10; k++) {
            TimesAtA(u, v, tmp);
            TimesAtA(v, u, tmp);
        }
        double vbv = 0, vv = 0;
        for (int i = 0; i < n; i++) {
            vbv += u[i] * v[i];
            vv += v[i] * v[i];
        }
        Console.WriteLine(Math.Sqrt(vbv / vv));
    }
}
