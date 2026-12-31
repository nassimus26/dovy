// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// append in C# at its best: the pieces formatted straight into the free room at
// the end of an ArrayBufferWriter, and the sevens counted by the library's
// vectorized count.

using System;
using System.Buffers;

static class Program {
    static void Main(string[] args) {
        int size = args.Length > 0 ? int.Parse(args[0]) : 1000;
        var text = new ArrayBufferWriter<byte>();
        for (int i = 0; i < size; i++) {
            Span<byte> room = text.GetSpan(32);
            room[0] = (byte)'x';
            i.TryFormat(room[1..], out int digits);
            room[digits + 1] = (byte)',';
            text.Advance(digits + 2);
        }
        int sevens = text.WrittenSpan.Count((byte)'7');
        Console.WriteLine($"{text.WrittenCount} {sevens}");
    }
}
