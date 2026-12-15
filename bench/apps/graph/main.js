// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// graph in JavaScript, written as main.dovy is: an array of edge arrays,
// and Dijkstra's shortest paths from four sources with a binary heap
// (JavaScript's library has none, so it is written here), stale entries
// skipped.

"use strict";

class Heap {
    constructor() {
        this.items = [];
    }

    push(dist, node) {
        const a = this.items;
        let i = a.length;
        a.push(null);
        while (i > 0) {
            const p = (i - 1) >> 1;
            if (a[p].dist <= dist) break;
            a[i] = a[p];
            i = p;
        }
        a[i] = { dist, node };
    }

    pop() {
        const a = this.items;
        const top = a[0];
        const last = a.pop();
        const n = a.length;
        if (n > 0) {
            let i = 0;
            for (;;) {
                let c = 2 * i + 1;
                if (c >= n) break;
                if (c + 1 < n && a[c + 1].dist < a[c].dist) c++;
                if (last.dist <= a[c].dist) break;
                a[i] = a[c];
                i = c;
            }
            a[i] = last;
        }
        return top;
    }
}

function main() {
    const n = process.argv.length > 2 ? parseInt(process.argv[2], 10) : 1000;
    const adj = [];
    let x = 1;
    for (let u = 0; u < n; u++) {
        const edges = [];
        for (let k = 0; k < 4; k++) {
            x = (x * 48271) % 2147483647;
            edges.push({ to: x % n, weight: 1 + (Math.floor(x / 7) % 100) });
        }
        adj.push(edges);
    }
    let totalReached = 0;
    const dist = new Array(n);
    for (let k = 0; k < 4; k++) {
        const source = Math.floor((k * n) / 4);
        dist.fill(-1);
        dist[source] = 0;
        const heap = new Heap();
        heap.push(0, source);
        while (heap.items.length > 0) {
            const it = heap.pop();
            if (it.dist > dist[it.node]) continue;
            for (const e of adj[it.node]) {
                const nd = it.dist + e.weight;
                if (dist[e.to] < 0 || nd < dist[e.to]) {
                    dist[e.to] = nd;
                    heap.push(nd, e.to);
                }
            }
        }
        let reached = 0, total = 0, far = 0;
        for (const d of dist) {
            if (d >= 0) {
                reached++;
                total += d;
                if (d > far) far = d;
            }
        }
        totalReached += reached;
        console.log(source, reached, total, far);
    }
    console.log(totalReached);
}

main();
