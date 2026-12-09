// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// hashmap in Go, written as main.dovy is, with the built-in map.
package main

import (
	"fmt"
	"os"
	"strconv"
)

func main() {
	size := 1000
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	rng := size/2 + 1
	counts := map[int]int{}
	x := 1
	for i := 0; i < size; i++ {
		x = x * 48271 % 2147483647
		counts[x%rng]++
	}
	hits, total := 0, 0
	for k := 0; k < rng; k++ {
		if c, ok := counts[k]; ok {
			hits++
			total += c * k % 1000
		}
	}
	fmt.Println(len(counts), hits, total)
}
