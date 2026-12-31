// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in C# at its best: the two rows, each filled in two passes.
// The first takes what comes from the row above, the second what comes from
// the left, both eight cells at a time.

using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Runtime.Intrinsics;
using System.Runtime.Intrinsics.X86;

static class Program {
    // No word is longer than 64 letters; a row has room for whole vectors.
    const int Room = 80;

    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    static long Distance(byte[] a, byte[] b, int[] row, int[] first, int[] second) {
        byte[] s = a.Length <= b.Length ? a : b;
        byte[] t = a.Length <= b.Length ? b : a;
        int m = s.Length;
        for (int j = 0; j < m; j++) row[j] = s[j];
        for (int j = 0; j <= m; j++) first[j] = j;
        ref int letters = ref MemoryMarshal.GetArrayDataReference(row);
        ref int prev = ref MemoryMarshal.GetArrayDataReference(first);
        ref int curr = ref MemoryMarshal.GetArrayDataReference(second);
        var one = Vector256.Create(1);
        var two = Vector256.Create(2);
        var four = Vector256.Create(4);
        var steps = Vector256.Create(1, 2, 3, 4, 5, 6, 7, 8);
        var by1 = Vector256.Create(0, 0, 1, 2, 3, 4, 5, 6);
        var by2 = Vector256.Create(0, 0, 0, 1, 2, 3, 4, 5);
        var by4 = Vector256.Create(0, 0, 0, 0, 0, 1, 2, 3);
        var last = Vector256.Create(7);
        for (int i = 0; i < t.Length; i++) {
            var c = Vector256.Create((int)t[i]);
            for (int j = 0; j < m; j += 8) {
                // -1 where the letters are the same.
                var same = Vector256.Equals(Vector256.LoadUnsafe(ref letters, (nuint)j), c);
                var diagonal = Vector256.LoadUnsafe(ref prev, (nuint)j) + same;
                var up = Vector256.LoadUnsafe(ref prev, (nuint)(j + 1));
                (Vector256.Min(up, diagonal) + one).StoreUnsafe(ref curr, (nuint)(j + 1));
            }
            // What comes from the left: the smallest so far, plus one for each
            // step from it, by steps of one, two and four, then from the eight
            // cells before.
            curr = i + 1;
            var left = Vector256.Create(i + 1);
            for (int j = 1; j <= m; j += 8) {
                var x = Vector256.LoadUnsafe(ref curr, (nuint)j);
                x = Vector256.Min(x, Avx2.PermuteVar8x32(x, by1) + one);
                x = Vector256.Min(x, Avx2.PermuteVar8x32(x, by2) + two);
                x = Vector256.Min(x, Avx2.PermuteVar8x32(x, by4) + four);
                x = Vector256.Min(x, left + steps);
                x.StoreUnsafe(ref curr, (nuint)j);
                left = Avx2.PermuteVar8x32(x, last);
            }
            ref int swap = ref prev;
            prev = ref curr;
            curr = ref swap;
        }
        return Unsafe.Add(ref prev, m);
    }

    static void Main(string[] args) {
        int size = args.Length > 0 ? int.Parse(args[0]) : 60;
        ReadOnlySpan<byte> letters = "abcd"u8;
        var words = new byte[size][];
        long x = 1;
        for (int k = 0; k < size; k++) {
            x = x * 48271 % 2147483647;
            var w = new byte[8 + x % 57];
            for (int q = 0; q < w.Length; q++) {
                x = x * 48271 % 2147483647;
                w[q] = letters[(int)(x % 4)];
            }
            words[k] = w;
        }
        int[] row = new int[Room], first = new int[Room], second = new int[Room];
        long sum = 0, pairs = 0;
        for (int i = 0; i < words.Length; i++)
            for (int j = i + 1; j < words.Length; j++) {
                sum += Distance(words[i], words[j], row, first, second);
                pairs++;
            }
        Console.WriteLine(pairs + " " + sum);
    }
}
