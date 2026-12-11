// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// format in C#, written as main.dovy is: string interpolation, Split,
// long.Parse.

using System;

static class Program {
    static void Main(string[] args) {
        long size = args.Length > 0 ? long.Parse(args[0]) : 1000;
        long total = 0, bytes = 0;
        for (long i = 0; i < size; i++) {
            string line = $"item-{i}:{i * 7 % 1000}";
            bytes += line.Length;
            string[] fields = line.Split(':');
            total += long.Parse(fields[1]);
        }
        Console.WriteLine($"{total} {bytes}");
    }
}
