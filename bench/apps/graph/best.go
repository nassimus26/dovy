// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// graph in Go at its best: Dijkstra's shortest paths from four sources with a
// heap written for its items, since container/heap makes an interface value of
// each; stale entries skipped.

package main

import (
	"fmt"
	"os"
	"strconv"
)

type Edge struct{ to, weight int64 }
type Item struct{ dist, node int64 }
type Queue []Item

func (q *Queue) Push(it Item) {
	h := append(*q, it)
	i := len(h) - 1
	for i > 0 {
		up := (i - 1) / 2
		if h[up].dist <= it.dist {
			break
		}
		h[i] = h[up]
		i = up
	}
	h[i] = it
	*q = h
}

func (q *Queue) Pop() Item {
	h := *q
	top := h[0]
	last := h[len(h)-1]
	h = h[:len(h)-1]
	*q = h
	if len(h) == 0 {
		return top
	}
	i := 0
	for {
		down := 2*i + 1
		if down >= len(h) {
			break
		}
		if down+1 < len(h) && h[down+1].dist < h[down].dist {
			down++
		}
		if h[down].dist >= last.dist {
			break
		}
		h[i] = h[down]
		i = down
	}
	h[i] = last
	return top
}

func main() {
	var n int64 = 1000
	if len(os.Args) > 1 {
		n, _ = strconv.ParseInt(os.Args[1], 10, 64)
	}
	adj := make([][]Edge, n)
	var x int64 = 1
	for u := int64(0); u < n; u++ {
		adj[u] = make([]Edge, 0, 4)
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
		q := Queue{{0, source}}
		for len(q) > 0 {
			it := q.Pop()
			if it.dist > dist[it.node] {
				continue
			}
			for _, e := range adj[it.node] {
				nd := it.dist + e.weight
				if dist[e.to] < 0 || nd < dist[e.to] {
					dist[e.to] = nd
					q.Push(Item{nd, e.to})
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
