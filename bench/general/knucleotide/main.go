// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// k-nucleotide in Go, written as main.dovy is, with the built-in map.
package main

import (
	"fmt"
	"os"
	"strconv"
)

func count(seq []int, k int) map[int]int {
	counts := map[int]int{}
	mask := (1 << (2 * k)) - 1
	key := 0
	for i, c := range seq {
		key = ((key << 2) | c) & mask
		if i >= k-1 {
			counts[key]++
		}
	}
	return counts
}

func main() {
	size := 1000
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	seq := []int{}
	x := 1
	for i := 0; i < size; i++ {
		x = x * 48271 % 2147483647
		seq = append(seq, x/8%4)
	}
	target := []int{2, 2, 3, 0, 3, 3, 3, 3, 0, 0, 3, 3, 3, 0, 3, 0, 2, 3}
	for _, k := range []int{1, 2, 3, 4, 6, 12, 18} {
		counts := count(seq, k)
		best := 0
		for _, n := range counts {
			if n > best {
				best = n
			}
		}
		key := 0
		for j := 0; j < k; j++ {
			key = (key << 2) | target[j]
		}
		fmt.Println(k, len(counts), best, counts[key])
	}
}
