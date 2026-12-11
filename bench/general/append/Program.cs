// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// append in C#, written as main.dovy is, with a StringBuilder: += on a C#
// string copies the whole text each time, and C# programs do not grow a
// text that way.

using System;
using System.Text;

static class Program {
    static void Main(string[] args) {
        int size = args.Length > 0 ? int.Parse(args[0]) : 1000;
        var b = new StringBuilder();
        for (int i = 0; i < size; i++) {
            b.Append($"x{i},");
        }
        string text = b.ToString();
        long sevens = 0;
        foreach (char c in text) {
            if (c == '7') sevens++;
        }
        Console.WriteLine($"{text.Length} {sevens}");
    }
}
