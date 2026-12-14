// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// tasks in C#, written as main.dovy is: SIZE tasks, one per job, each
// computing the Collatz length of its number and writing it to a bounded
// Channel of 1024, while the main task reads every result.

using System;
using System.Threading.Channels;
using System.Threading.Tasks;

static class Program {
    static long Collatz(long n) {
        long steps = 0;
        while (n != 1) {
            n = n % 2 == 0 ? n / 2 : 3 * n + 1;
            steps++;
        }
        return steps;
    }

    static async Task Main(string[] args) {
        long size = args.Length > 0 ? long.Parse(args[0]) : 1000;
        var results = Channel.CreateBounded<long>(1024);
        var spawner = Task.Run(() => {
            for (long i = 0; i < size; i++) {
                long n = i + 1;
                _ = Task.Run(async () => await results.Writer.WriteAsync(Collatz(n)));
            }
        });
        long total = 0, longest = 0;
        for (long i = 0; i < size; i++) {
            long steps = await results.Reader.ReadAsync();
            total += steps;
            longest = Math.Max(longest, steps);
        }
        await spawner;
        Console.WriteLine($"{total} {longest}");
    }
}
