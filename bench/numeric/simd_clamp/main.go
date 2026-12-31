// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Clamping a list of float32 in place in Go, eight lanes at a time.
// Vectors come from `simd/archsimd`, which Go 1.27 has behind GOEXPERIMENT=simd.
package main

import (
	"fmt"
	"os"
	. "simd/archsimd"
	"strconv"
)

func clampAll(xs []float32, lo, hi float32) {
	l, h := BroadcastFloat32x8(lo), BroadcastFloat32x8(hi)
	for len(xs) >= 8 {
		LoadFloat32x8(xs).Max(l).Min(h).Store(xs)
		xs = xs[8:]
	}
	ClearAVXUpperBits() // what follows is scalar
	for i := range xs {
		xs[i] = min(max(xs[i], lo), hi)
	}
}

func main() {
	n := 1000
	if len(os.Args) > 1 {
		n, _ = strconv.Atoi(os.Args[1])
	}
	xs := make([]float32, n)
	for i := range xs {
		xs[i] = float32(i%23) - 11
	}
	total := 0.0
	for k := range 200 {
		bound := float32(10 - k%10)
		clampAll(xs, -bound, bound)
		total += float64(xs[k%n])
	}
	sum := 0.0
	for _, x := range xs {
		sum += float64(x)
	}
	fmt.Println(strconv.FormatFloat(total, 'g', -1, 64))
	fmt.Println(strconv.FormatFloat(sum, 'g', -1, 64))
}
