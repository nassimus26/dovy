// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// graph in plain C, the reference for main.dovy: a directed graph of SIZE
// nodes and four weighted edges each, every node's edges in an array of
// its own, and Dijkstra's shortest paths from four sources with a binary
// heap, stale entries skipped.

#include <stdio.h>
#include <stdlib.h>

typedef struct { long long to, weight; } Edge;
typedef struct { Edge *edges; long long len, room; } Node;
typedef struct { long long dist, node; } Item;

static Item *heap;
static long long heap_len, heap_room;

static void heap_push(Item it) {
    if (heap_len == heap_room) heap = realloc(heap, (heap_room = heap_room ? heap_room * 2 : 64) * sizeof(Item));
    long long i = heap_len++;
    while (i > 0) {
        long long p = (i - 1) / 2;
        if (heap[p].dist <= it.dist) break;
        heap[i] = heap[p];
        i = p;
    }
    heap[i] = it;
}

static Item heap_pop(void) {
    Item top = heap[0], last = heap[--heap_len];
    long long i = 0;
    for (;;) {
        long long c = 2 * i + 1;
        if (c >= heap_len) break;
        if (c + 1 < heap_len && heap[c + 1].dist < heap[c].dist) c++;
        if (last.dist <= heap[c].dist) break;
        heap[i] = heap[c];
        i = c;
    }
    if (heap_len > 0) heap[i] = last;
    return top;
}

int main(int argc, char **argv) {
    long long n = argc > 1 ? atoll(argv[1]) : 1000;
    Node *adj = calloc(n, sizeof(Node));
    long long x = 1;
    for (long long u = 0; u < n; u++) {
        for (int k = 0; k < 4; k++) {
            x = x * 48271 % 2147483647;
            Node *a = &adj[u];
            if (a->len == a->room) a->edges = realloc(a->edges, (a->room = a->room ? a->room * 2 : 4) * sizeof(Edge));
            a->edges[a->len++] = (Edge){x % n, 1 + x / 7 % 100};
        }
    }
    long long *dist = malloc(n * sizeof(long long));
    long long total_reached = 0;
    for (int k = 0; k < 4; k++) {
        long long source = k * n / 4;
        for (long long i = 0; i < n; i++) dist[i] = -1;
        dist[source] = 0;
        heap_push((Item){0, source});
        while (heap_len > 0) {
            Item it = heap_pop();
            if (it.dist > dist[it.node]) continue;
            Node *a = &adj[it.node];
            for (long long e = 0; e < a->len; e++) {
                long long v = a->edges[e].to, nd = it.dist + a->edges[e].weight;
                if (dist[v] < 0 || nd < dist[v]) {
                    dist[v] = nd;
                    heap_push((Item){nd, v});
                }
            }
        }
        long long reached = 0, total = 0, far = 0;
        for (long long i = 0; i < n; i++) {
            if (dist[i] >= 0) {
                reached++;
                total += dist[i];
                if (dist[i] > far) far = dist[i];
            }
        }
        total_reached += reached;
        printf("%lld %lld %lld %lld\n", source, reached, total, far);
    }
    printf("%lld\n", total_reached);
    return 0;
}
