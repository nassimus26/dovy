// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// channels in C# at its best: bounded channels that know they have one reader
// and one writer, and numbers taken and given without a wait while there are any.

using System;
using System.Threading.Channels;
using System.Threading.Tasks;

static class Program {
    static Channel<long> Make() => Channel.CreateBounded<long>(new BoundedChannelOptions(64) { SingleReader = true, SingleWriter = true });

    static async Task Stage(ChannelReader<long> input, ChannelWriter<long> output) {
        while (await input.WaitToReadAsync()) {
            while (input.TryRead(out long v)) {
                if (!output.TryWrite(v + 1)) await output.WriteAsync(v + 1);
            }
        }
        output.Complete();
    }

    static async Task Produce(ChannelWriter<long> output, long size) {
        for (long i = 0; i < size; i++) {
            if (!output.TryWrite(i)) await output.WriteAsync(i);
        }
        output.Complete();
    }

    static async Task Main(string[] args) {
        long size = args.Length > 0 ? long.Parse(args[0]) : 1000;
        var first = Make();
        var last = first;
        for (int s = 0; s < 4; s++) {
            var input = last;
            var output = Make();
            _ = Task.Run(() => Stage(input.Reader, output.Writer));
            last = output;
        }
        _ = Task.Run(() => Produce(first.Writer, size));
        long sum = 0;
        while (await last.Reader.WaitToReadAsync()) {
            while (last.Reader.TryRead(out long v)) sum += v;
        }
        Console.WriteLine(sum);
    }
}
