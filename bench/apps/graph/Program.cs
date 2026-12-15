// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// graph in C#, written as main.dovy is: a List of edge lists, and
// Dijkstra's shortest paths from four sources with the library's
// PriorityQueue, stale entries skipped.

using System;
using System.Collections.Generic;

readonly record struct Edge(int To, long Weight);

static class Program {
    static void Main(string[] args) {
        int n = args.Length > 0 ? int.Parse(args[0]) : 1000;
        var adj = new List<List<Edge>>(n);
        long x = 1;
        for (int u = 0; u < n; u++) {
            var edges = new List<Edge>();
            for (int k = 0; k < 4; k++) {
                x = x * 48271 % 2147483647;
                edges.Add(new Edge((int)(x % n), 1 + x / 7 % 100));
            }
            adj.Add(edges);
        }
        long totalReached = 0;
        var dist = new long[n];
        for (int k = 0; k < 4; k++) {
            int source = (int)((long)k * n / 4);
            Array.Fill(dist, -1);
            dist[source] = 0;
            var queue = new PriorityQueue<int, long>();
            queue.Enqueue(source, 0);
            while (queue.TryDequeue(out int u, out long d)) {
                if (d > dist[u]) continue;
                foreach (var e in adj[u]) {
                    long nd = d + e.Weight;
                    if (dist[e.To] < 0 || nd < dist[e.To]) {
                        dist[e.To] = nd;
                        queue.Enqueue(e.To, nd);
                    }
                }
            }
            long reached = 0, total = 0, far = 0;
            foreach (long dd in dist) {
                if (dd >= 0) {
                    reached++;
                    total += dd;
                    far = Math.Max(far, dd);
                }
            }
            totalReached += reached;
            Console.WriteLine($"{source} {reached} {total} {far}");
        }
        Console.WriteLine(totalReached);
    }
}
