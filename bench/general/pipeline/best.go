// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// pipeline in Go at its best: the same steps in one loop, without the slices
// between them.
package main

import (
	"fmt"
	"os"
	"strconv"
)

func pass(xs []int, round int) int {
	r := 0
	for _, x := range xs {
		v := x*round + 1
		if v%2 == 0 {
			r = (r + v/2) % 1000000007
		}
	}
	return r
}

func main() {
	size := 1000
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	x := 1
	xs := make([]int, size)
	for i := range xs {
		x = x * 48271 % 2147483647
		xs[i] = x % 100000
	}
	result := 0
	for round := 1; round <= 10; round++ {
		result = (result + pass(xs, round)) % 1000000007
	}
	fmt.Println(result)
}
