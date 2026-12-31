// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// stencil in Go at its best: two slices of rows, a row's cells worked out
// four at a time.
// Vectors come from `simd/archsimd`, which Go 1.27 has behind GOEXPERIMENT=simd.
package main

import (
	"fmt"
	"os"
	. "simd/archsimd"
	"strconv"
)

func average(out, up, here, down []float64) {
	n := len(out)
	up, here, down = up[:n], here[:n], down[:n]
	fifth := BroadcastFloat64x4(0.2)
	j := 1
	for ; j+5 <= n; j += 4 {
		sum := LoadFloat64x4(up[j:]).Add(LoadFloat64x4(down[j:])).Add(LoadFloat64x4(here[j-1:]))
		sum.Add(LoadFloat64x4(here[j+1:])).Add(LoadFloat64x4(here[j:])).Mul(fifth).Store(out[j:])
	}
	ClearAVXUpperBits() // what follows is scalar
	for ; j < n-1; j++ {
		out[j] = (up[j] + down[j] + here[j-1] + here[j+1] + here[j]) * 0.2
	}
}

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
			average(next[i], grid[i-1], grid[i], grid[i+1])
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
