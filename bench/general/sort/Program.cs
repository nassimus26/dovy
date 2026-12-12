// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// sort in C#, written as main.dovy is: the standard stable sort by key
// (OrderBy) for the records, List.Sort for the numbers.

using System;
using System.Collections.Generic;
using System.Linq;

readonly record struct Record(long Id, long Score);

static class Program {
    static void Main(string[] args) {
        int size = args.Length > 0 ? int.Parse(args[0]) : 1000;
        long x = 1;
        var records = new List<Record>();
        var numbers = new List<long>();
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647;
            records.Add(new Record(i, x % 1000));
            numbers.Add(x);
        }
        List<Record> byScore = records.OrderBy(r => r.Score).ToList();
        long check = 0;
        foreach (Record r in byScore) check = (check * 31 + r.Id) % 1000000007;
        var sorted = new List<long>(numbers);
        sorted.Sort();
        Console.WriteLine($"{check} {sorted[0]} {sorted[size / 2]} {sorted[size - 1]}");
    }
}
