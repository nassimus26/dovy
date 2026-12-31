// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// `y = a * x + y` over lists of float32 in Go, eight lanes at a time.
// Vectors come from `simd/archsimd`, which Go 1.27 has behind GOEXPERIMENT=simd.
package main

import (
	"fmt"
	"os"
	. "simd/archsimd"
	"strconv"
)

func saxpy(a float32, x, y []float32) {
	factor := BroadcastFloat32x8(a)
	for len(x) >= 8 && len(y) >= 8 {
		LoadFloat32x8(x).MulAdd(factor, LoadFloat32x8(y)).Store(y)
		x, y = x[8:], y[8:]
	}
	ClearAVXUpperBits() // what follows is scalar
	for i := range x {
		y[i] += a * x[i]
	}
}

func main() {
	n := 1000
	if len(os.Args) > 1 {
		n, _ = strconv.Atoi(os.Args[1])
	}
	x, y := make([]float32, n), make([]float32, n)
	for i := range x {
		x[i], y[i] = float32(i%13)*0.25, float32(i%7)
	}
	for k := range 200 {
		a := float32(0.5)
		if k%2 == 1 {
			a = -0.5
		}
		saxpy(a, x, y)
	}
	sum := 0.0
	for _, v := range y {
		sum += float64(v)
	}
	fmt.Println(strconv.FormatFloat(sum, 'g', -1, 64))
}
