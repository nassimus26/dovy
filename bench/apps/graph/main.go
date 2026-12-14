// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// graph in Go, written as main.dovy is: a slice of edge slices, and
// Dijkstra's shortest paths from four sources with container/heap, stale
// entries skipped.

package main

import (
	"container/heap"
	"fmt"
	"os"
	"strconv"
)

type Edge struct{ to, weight int64 }
type Item struct{ dist, node int64 }
type Queue []Item

func (q Queue) Len() int           { return len(q) }
func (q Queue) Less(i, j int) bool { return q[i].dist < q[j].dist }
func (q Queue) Swap(i, j int)      { q[i], q[j] = q[j], q[i] }
func (q *Queue) Push(x any)        { *q = append(*q, x.(Item)) }
func (q *Queue) Pop() any {
	old := *q
	it := old[len(old)-1]
	*q = old[:len(old)-1]
	return it
}

func main() {
	var n int64 = 1000
	if len(os.Args) > 1 {
		n, _ = strconv.ParseInt(os.Args[1], 10, 64)
	}
	adj := make([][]Edge, n)
	var x int64 = 1
	for u := int64(0); u < n; u++ {
		for k := 0; k < 4; k++ {
			x = x * 48271 % 2147483647
			adj[u] = append(adj[u], Edge{x % n, 1 + x/7%100})
		}
	}
	var totalReached int64
	for k := int64(0); k < 4; k++ {
		source := k * n / 4
		dist := make([]int64, n)
		for i := range dist {
			dist[i] = -1
		}
		dist[source] = 0
		q := &Queue{{0, source}}
		for q.Len() > 0 {
			it := heap.Pop(q).(Item)
			if it.dist > dist[it.node] {
				continue
			}
			for _, e := range adj[it.node] {
				nd := it.dist + e.weight
				if dist[e.to] < 0 || nd < dist[e.to] {
					dist[e.to] = nd
					heap.Push(q, Item{nd, e.to})
				}
			}
		}
		var reached, total, far int64
		for _, d := range dist {
			if d >= 0 {
				reached++
				total += d
				if d > far {
					far = d
				}
			}
		}
		totalReached += reached
		fmt.Println(source, reached, total, far)
	}
	fmt.Println(totalReached)
}
