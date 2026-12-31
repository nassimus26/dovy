// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// binary-trees in Go at its best: the nodes of a tree live side by side in
// one slice and name their children by position, so a tree is let go all at
// once and the collector has nothing to follow.
package main

import (
	"fmt"
	"os"
	"strconv"
)

type node struct{ left, right int32 }

func build(pool *[]node, depth int) int32 {
	n := node{-1, -1}
	if depth > 0 {
		n.left = build(pool, depth-1)
		n.right = build(pool, depth-1)
	}
	*pool = append(*pool, n)
	return int32(len(*pool) - 1)
}

func check(pool []node, at int32) int {
	n := pool[at]
	c := 1
	if n.left >= 0 {
		c += check(pool, n.left)
	}
	if n.right >= 0 {
		c += check(pool, n.right)
	}
	return c
}

func tree(pool *[]node, depth int) int {
	*pool = (*pool)[:0]
	root := build(pool, depth)
	return check(*pool, root)
}

func main() {
	size := 10
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	maxDepth := size
	if maxDepth < 6 {
		maxDepth = 6
	}
	pool := make([]node, 0, 2<<(maxDepth+1))
	fmt.Printf("stretch tree of depth %d\t check: %d\n", maxDepth+1, tree(&pool, maxDepth+1))
	longPool := make([]node, 0, 2<<maxDepth)
	longLived := build(&longPool, maxDepth)
	for depth := 4; depth <= maxDepth; depth += 2 {
		iterations := 1 << (maxDepth - depth + 4)
		total := 0
		for i := 0; i < iterations; i++ {
			total += tree(&pool, depth)
		}
		fmt.Printf("%d\t trees of depth %d\t check: %d\n", iterations, depth, total)
	}
	fmt.Printf("long lived tree of depth %d\t check: %d\n", maxDepth, check(longPool, longLived))
}
