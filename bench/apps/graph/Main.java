// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// graph in Java, written as main.dovy is: an ArrayList of edge lists, and
// Dijkstra's shortest paths from four sources with java.util's
// PriorityQueue, stale entries skipped.

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.PriorityQueue;

public class Main {
    record Edge(int to, long weight) {}

    record Item(long dist, int node) {}

    public static void main(String[] args) {
        int n = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        List<List<Edge>> adj = new ArrayList<>(n);
        long x = 1;
        for (int u = 0; u < n; u++) {
            List<Edge> edges = new ArrayList<>();
            for (int k = 0; k < 4; k++) {
                x = x * 48271 % 2147483647;
                edges.add(new Edge((int) (x % n), 1 + x / 7 % 100));
            }
            adj.add(edges);
        }
        long totalReached = 0;
        long[] dist = new long[n];
        for (int k = 0; k < 4; k++) {
            int source = (int) ((long) k * n / 4);
            Arrays.fill(dist, -1);
            dist[source] = 0;
            PriorityQueue<Item> queue = new PriorityQueue<>((a, b) -> Long.compare(a.dist(), b.dist()));
            queue.add(new Item(0, source));
            while (!queue.isEmpty()) {
                Item it = queue.poll();
                if (it.dist() > dist[it.node()]) continue;
                for (Edge e : adj.get(it.node())) {
                    long nd = it.dist() + e.weight();
                    if (dist[e.to()] < 0 || nd < dist[e.to()]) {
                        dist[e.to()] = nd;
                        queue.add(new Item(nd, e.to()));
                    }
                }
            }
            long reached = 0, total = 0, far = 0;
            for (long d : dist) {
                if (d >= 0) {
                    reached++;
                    total += d;
                    far = Math.max(far, d);
                }
            }
            totalReached += reached;
            System.out.println(source + " " + reached + " " + total + " " + far);
        }
        System.out.println(totalReached);
    }
}
