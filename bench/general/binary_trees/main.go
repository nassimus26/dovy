// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// binary-trees in Go, written as main.dovy is: nodes on the garbage-
// collected heap.
package main

import (
	"fmt"
	"os"
	"strconv"
)

type Node struct{ left, right *Node }

func make_(depth int) *Node {
	if depth == 0 {
		return &Node{}
	}
	return &Node{make_(depth - 1), make_(depth - 1)}
}

func check(n *Node) int {
	c := 1
	if n.left != nil {
		c += check(n.left)
	}
	if n.right != nil {
		c += check(n.right)
	}
	return c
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
	fmt.Printf("stretch tree of depth %d\t check: %d\n", maxDepth+1, check(make_(maxDepth+1)))
	longLived := make_(maxDepth)
	for depth := 4; depth <= maxDepth; depth += 2 {
		iterations := 1 << (maxDepth - depth + 4)
		total := 0
		for i := 0; i < iterations; i++ {
			total += check(make_(depth))
		}
		fmt.Printf("%d\t trees of depth %d\t check: %d\n", iterations, depth, total)
	}
	fmt.Printf("long lived tree of depth %d\t check: %d\n", maxDepth, check(longLived))
}
