// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// format in C# at its best: every line written over one buffer on the stack,
// and the field read where it is.

using System;

static class Program {
    static void Main(string[] args) {
        long size = args.Length > 0 ? long.Parse(args[0]) : 1000;
        long total = 0, bytes = 0;
        Span<byte> line = stackalloc byte[64];
        for (long i = 0; i < size; i++) {
            "item-"u8.CopyTo(line);
            i.TryFormat(line[5..], out int digits);
            int n = 5 + digits;
            line[n++] = (byte)':';
            (i * 7 % 1000).TryFormat(line[n..], out digits);
            n += digits;
            bytes += n;
            total += long.Parse(line[(line.IndexOf((byte)':') + 1)..n]);
        }
        Console.WriteLine($"{total} {bytes}");
    }
}
