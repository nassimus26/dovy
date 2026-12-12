// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// channels in C#, written as main.dovy is: tasks and bounded channels
// (System.Threading.Channels), each closed at the end.

using System;
using System.Threading.Channels;
using System.Threading.Tasks;

static class Program {
    static async Task Main(string[] args) {
        long size = args.Length > 0 ? long.Parse(args[0]) : 1000;
        var first = Channel.CreateBounded<long>(64);
        var last = first;
        for (int s = 0; s < 4; s++) {
            var input = last;
            var output = Channel.CreateBounded<long>(64);
            _ = Task.Run(async () => {
                await foreach (long v in input.Reader.ReadAllAsync()) await output.Writer.WriteAsync(v + 1);
                output.Writer.Complete();
            });
            last = output;
        }
        _ = Task.Run(async () => {
            for (long i = 0; i < size; i++) await first.Writer.WriteAsync(i);
            first.Writer.Complete();
        });
        long sum = 0;
        await foreach (long v in last.Reader.ReadAllAsync()) sum += v;
        Console.WriteLine(sum);
    }
}
