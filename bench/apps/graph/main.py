# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0

# graph in Python, written as main.dovy is: a directed graph of SIZE nodes
# and four weighted edges each, generated from a seed, kept as a list of
# edge lists, and Dijkstra's shortest paths from four sources with the
# library's binary heap (heapq), stale entries skipped.

import heapq
import sys


def main():
    n = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    adj = [[] for _ in range(n)]
    x = 1
    for u in range(n):
        for _ in range(4):
            x = x * 48271 % 2147483647
            adj[u].append((x % n, 1 + x // 7 % 100))
    total_reached = 0
    for k in range(4):
        source = k * n // 4
        dist = [-1] * n
        dist[source] = 0
        heap = [(0, source)]
        while heap:
            d, u = heapq.heappop(heap)
            if d > dist[u]:
                continue
            for v, w in adj[u]:
                nd = d + w
                if dist[v] < 0 or nd < dist[v]:
                    dist[v] = nd
                    heapq.heappush(heap, (nd, v))
        reached = 0
        total = 0
        far = 0
        for d in dist:
            if d >= 0:
                reached += 1
                total += d
                if d > far:
                    far = d
        total_reached += reached
        print(source, reached, total, far)
    print(total_reached)


main()
