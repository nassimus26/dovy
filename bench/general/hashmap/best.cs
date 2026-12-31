// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// hashmap in C# at its best: Dictionary, made large enough for every key of the
// range, which is known.

using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

static class Program {
    static void Main(string[] args) {
        long size = args.Length > 0 ? long.Parse(args[0]) : 1000, range = size / 2 + 1;
        var counts = new Dictionary<long, long>((int)range);
        long x = 1;
        for (long i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            CollectionsMarshal.GetValueRefOrAddDefault(counts, x % range, out _) += 1;
        }
        long hits = 0, total = 0;
        for (long k = 0; k < range; k++) {
            if (counts.TryGetValue(k, out long c)) {
                hits++;
                total += c * k % 1000;
            }
        }
        Console.WriteLine($"{counts.Count} {hits} {total}");
    }
}
