// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// levenshtein in C#, written as main.dovy is.

using System;
using System.Collections.Generic;
using System.Text;

static class Program {
    static long Distance(string a, string b) {
        string s = a.Length <= b.Length ? a : b;
        string t = a.Length <= b.Length ? b : a;
        int m = s.Length, n = t.Length;
        long[] prev = new long[m + 1], curr = new long[m + 1];
        for (int j = 0; j <= m; j++) prev[j] = j;
        for (int i = 1; i <= n; i++) {
            curr[0] = i;
            char c = t[i - 1];
            for (int j = 1; j <= m; j++) {
                long cost = s[j - 1] == c ? 0 : 1;
                curr[j] = Math.Min(Math.Min(prev[j] + 1, curr[j - 1] + 1), prev[j - 1] + cost);
            }
            (prev, curr) = (curr, prev);
        }
        return prev[m];
    }

    static void Main(string[] args) {
        int size = args.Length > 0 ? int.Parse(args[0]) : 60;
        string[] letters = { "a", "b", "c", "d" };
        var words = new List<string>();
        long x = 1;
        for (int k = 0; k < size; k++) {
            x = x * 48271 % 2147483647;
            long len = 8 + x % 57;
            var w = new StringBuilder();
            for (long q = 0; q < len; q++) {
                x = x * 48271 % 2147483647;
                w.Append(letters[x % 4]);
            }
            words.Add(w.ToString());
        }
        long sum = 0, pairs = 0;
        for (int i = 0; i < words.Count; i++)
            for (int j = i + 1; j < words.Count; j++) {
                sum += Distance(words[i], words[j]);
                pairs++;
            }
        Console.WriteLine(pairs + " " + sum);
    }
}
