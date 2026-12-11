// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// words in C#, written as main.dovy is, with a StringBuilder and a
// Dictionary.

using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

static class Program {
    static void Main(string[] args) {
        long size = args.Length > 0 ? long.Parse(args[0]) : 1000;
        string[] syllables = { "ka", "to", "mi", "re", "su", "no", "ha", "li", "ve", "do", "pa", "xu" };
        var text = new StringBuilder();
        long x = 1;
        for (long i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            long parts = 1 + x % 3, y = x;
            for (long k = 0; k < parts; k++) {
                text.Append(syllables[(int)(y % 12)]);
                y /= 12;
            }
            text.Append(' ');
        }
        string[] words = text.ToString().Trim().Split(' ');
        var counts = new Dictionary<string, long>();
        foreach (string w in words) {
            CollectionsMarshal.GetValueRefOrAddDefault(counts, w, out _) += 1;
        }
        long best = 0, once = 0;
        foreach (var e in counts) {
            if (e.Value > best) {
                best = e.Value;
            }
            if (e.Value == 1) {
                once += e.Key.Length;
            }
        }
        long upper = 0;
        foreach (string w in words) {
            if (w.ToUpperInvariant().StartsWith("KA", StringComparison.Ordinal)) {
                upper++;
            }
        }
        Console.WriteLine($"{words.Length} {counts.Count} {best} {once} {upper}");
    }
}
