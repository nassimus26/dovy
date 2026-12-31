// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// words in C# at its best: every word a slice of the text, looked for in the
// dictionary as a span, and the upper-case copy of a word on the stack.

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
        ReadOnlySpan<char> all = text.ToString().AsSpan().Trim();
        var words = new List<Range>();
        foreach (Range w in all.Split(' ')) words.Add(w);
        var counts = new Dictionary<string, long>();
        var bySpan = counts.GetAlternateLookup<ReadOnlySpan<char>>();
        foreach (Range w in words) {
            CollectionsMarshal.GetValueRefOrAddDefault(bySpan, all[w], out _) += 1;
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
        Span<char> buffer = stackalloc char[8]; // no word is longer than 6 letters
        foreach (Range w in words) {
            Ascii.ToUpper(all[w], buffer, out int n);
            if (buffer[..n].StartsWith("KA")) {
                upper++;
            }
        }
        Console.WriteLine($"{words.Count} {counts.Count} {best} {once} {upper}");
    }
}
