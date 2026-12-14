// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// mapreduce in C#, written as main.dovy is: SIZE numbers split into four
// equal ranges, one thread each. A worker tests each of its numbers for
// primality by trial division and counts the primes per bucket in a
// Dictionary of its own; the main thread joins them and merges the maps.

using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading;

const int Workers = 4;
const long Buckets = 5000;

static bool IsPrime(long v)
{
    if (v < 2) return false;
    if (v % 2 == 0) return v == 2;
    for (long d = 3; d * d <= v; d += 2)
        if (v % d == 0) return false;
    return true;
}

static Dictionary<long, long> Work(long lo, long hi)
{
    var counts = new Dictionary<long, long>();
    for (long i = lo; i < hi; i++)
    {
        long x = (i + 1) * 2654435761L % 4294967291L;
        if (IsPrime(x % 100000000L))
        {
            long key = x % Buckets;
            counts[key] = counts.GetValueOrDefault(key) + 1;
        }
    }
    return counts;
}

long size = args.Length > 0 ? long.Parse(args[0]) : 1000;
var parts = new Dictionary<long, long>[Workers];
var threads = new Thread[Workers];
for (int w = 0; w < Workers; w++)
{
    int k = w;
    threads[w] = new Thread(() => parts[k] = Work(k * size / Workers, (k + 1) * size / Workers));
    threads[w].Start();
}
var merged = new Dictionary<long, long>();
for (int w = 0; w < Workers; w++)
{
    threads[w].Join();
    foreach (var (key, n) in parts[w]) merged[key] = merged.GetValueOrDefault(key) + n;
}
long primes = 0, best = 0, check = 0;
foreach (long n in merged.Values)
{
    primes += n;
    best = Math.Max(best, n);
}
var keys = merged.Keys.ToList();
keys.Sort();
foreach (long key in keys) check = (check * 31 + key * merged[key]) % 1000000007L;
Console.WriteLine($"{merged.Count} {primes} {best} {check}");
