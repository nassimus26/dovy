// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// sort in C# at its best: arrays sorted in place by the standard sort. It is not
// stable, so the records are compared by score, then by their place.

using System;

readonly record struct Record(long Id, long Score);

static class Program {
    static void Main(string[] args) {
        int size = args.Length > 0 ? int.Parse(args[0]) : 1000;
        long x = 1;
        var records = new Record[size];
        var numbers = new long[size];
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            records[i] = new Record(i, x % 1000);
            numbers[i] = x;
        }
        var byScore = (Record[])records.Clone();
        byScore.AsSpan().Sort(static (a, b) => a.Score != b.Score ? a.Score.CompareTo(b.Score) : a.Id.CompareTo(b.Id));
        long check = 0;
        foreach (Record r in byScore) check = (check * 31 + r.Id) % 1000000007;
        var sorted = (long[])numbers.Clone();
        Array.Sort(sorted);
        Console.WriteLine($"{check} {sorted[0]} {sorted[size / 2]} {sorted[size - 1]}");
    }
}
