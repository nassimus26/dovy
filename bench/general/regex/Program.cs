// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// regex in C#, written as main.dovy is, with a StringBuilder and
// System.Text.RegularExpressions (the patterns are compiled).

using System;
using System.Text;
using System.Text.RegularExpressions;

static class Program {
    static void Main(string[] args) {
        int size = args.Length > 0 ? int.Parse(args[0]) : 1000;
        var text = new StringBuilder();
        long x = 1;
        for (int i = 0; i < size; i++) {
            x = x * 48271 % 2147483647L;
            long k = x % 7;
            if (k == 0) {
                text.Append("user").Append(x % 1000).Append("@mail").Append(x % 50).Append(".example.com ");
            } else if (k == 1) {
                text.Append("2026-12-").Append(10 + x % 20).Append(' ');
            } else if (k == 2) {
                text.Append("call +33 6 ").Append(1000 + x % 9000).Append(" now ");
            } else {
                text.Append("lorem ipsum dolor ").Append(x % 100000).Append(" sit amet ");
            }
        }
        string all = text.ToString();
        long mails = 0, mailBytes = 0;
        var mail = new Regex("[a-z0-9]+@[a-z0-9]+\\.[a-z.]+", RegexOptions.Compiled | RegexOptions.CultureInvariant);
        for (Match m = mail.Match(all); m.Success; m = m.NextMatch()) {
            mails++;
            mailBytes += m.Length;
        }
        long days = 0;
        var day = new Regex("([0-9]{4})-([0-9]{2})-([0-9]{2})", RegexOptions.Compiled | RegexOptions.CultureInvariant);
        for (Match m = day.Match(all); m.Success; m = m.NextMatch()) {
            days += int.Parse(m.Groups[3].ValueSpan);
        }
        long words = 0, digits = 0;
        var word = new Regex("(lorem|dolor|amet) ([0-9]+)", RegexOptions.Compiled | RegexOptions.CultureInvariant);
        for (Match m = word.Match(all); m.Success; m = m.NextMatch()) {
            words++;
            digits += m.Groups[2].Length;
        }
        Console.WriteLine($"{all.Length} {mails} {mailBytes} {days} {words} {digits}");
    }
}
