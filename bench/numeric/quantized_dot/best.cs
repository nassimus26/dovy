// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// quantized-dot in C# at its best: sixteen bytes widened to 16 bits, multiplied
// and added in pairs, two vectors of sums at a time.

using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.Intrinsics;
using System.Runtime.Intrinsics.X86;

static class Program {
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static long Dot(sbyte[] a, sbyte[] b) {
        ref sbyte x = ref MemoryMarshal.GetArrayDataReference(a);
        ref sbyte y = ref MemoryMarshal.GetArrayDataReference(b);
        var s0 = Vector256<int>.Zero;
        var s1 = s0;
        int i = 0;
        for (; i + 32 <= a.Length; i += 32) {
            s0 += Avx2.MultiplyAddAdjacent(Avx2.ConvertToVector256Int16(Vector128.LoadUnsafe(ref x, (nuint)i)),
                Avx2.ConvertToVector256Int16(Vector128.LoadUnsafe(ref y, (nuint)i)));
            s1 += Avx2.MultiplyAddAdjacent(Avx2.ConvertToVector256Int16(Vector128.LoadUnsafe(ref x, (nuint)i + 16)),
                Avx2.ConvertToVector256Int16(Vector128.LoadUnsafe(ref y, (nuint)i + 16)));
        }
        int sum = Vector256.Sum(s0 + s1);
        for (; i < a.Length; i++) sum += a[i] * b[i];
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
