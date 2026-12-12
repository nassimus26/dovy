// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// k-nucleotide in C#, written as main.dovy is, with Dictionary.

using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

static class Program {
    static Dictionary<long, long> Count(long[] seq, int k) {
        var counts = new Dictionary<long, long>();
        long mask = (1L << (2 * k)) - 1, key = 0;
        for (int i = 0; i < seq.Length; i++) {
            key = ((key << 2) | seq[i]) & mask;
            if (i >= k - 1) CollectionsMarshal.GetValueRefOrAddDefault(counts, key, out _) += 1;
        }
        return counts;
    }

    static void Main(string[] args) {
        int size = args.Length > 0 ? int.Parse(args[0]) : 1000;
        var seq = new long[size];
        long x = 1;
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            seq[i] = x / 8 % 4;
        }
        long[] target = {2, 2, 3, 0, 3, 3, 3, 3, 0, 0, 3, 3, 3, 0, 3, 0, 2, 3};
        foreach (int k in new[] {1, 2, 3, 4, 6, 12, 18}) {
            var counts = Count(seq, k);
            long best = 0;
            foreach (long n in counts.Values) if (n > best) best = n;
            long key = 0;
            for (int j = 0; j < k; j++) key = (key << 2) | target[j];
            counts.TryGetValue(key, out long c);
            Console.WriteLine($"{k} {counts.Count} {best} {c}");
        }
    }
}
