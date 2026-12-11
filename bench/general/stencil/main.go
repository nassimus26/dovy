// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// stencil in Go: two slices of rows, the same loops, the rows taken once
// for the inner loop.
package main

import (
	"fmt"
	"os"
	"strconv"
)

func main() {
	n := 20
	if len(os.Args) > 1 {
		n, _ = strconv.Atoi(os.Args[1])
	}
	grid, next := make([][]float64, n), make([][]float64, n)
	for i := 0; i < n; i++ {
		grid[i], next[i] = make([]float64, n), make([]float64, n)
		for j := 0; j < n; j++ {
			grid[i][j] = float64((i*31 + j*17) % 10)
		}
	}
	for step := 0; step < 20; step++ {
		for i := 1; i < n-1; i++ {
			up, here, down, out := grid[i-1], grid[i], grid[i+1], next[i]
			for j := 1; j < n-1; j++ {
				out[j] = (up[j] + down[j] + here[j-1] + here[j+1] + here[j]) * 0.2
			}
		}
		grid, next = next, grid
	}
	sum := 0.0
	for _, row := range grid {
		for _, v := range row {
			sum += v
		}
	}
	fmt.Println(strconv.FormatFloat(sum, 'g', -1, 64))
	fmt.Println(strconv.FormatFloat(grid[n/2][n/2], 'g', -1, 64))
}
