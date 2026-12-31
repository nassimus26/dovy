// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product in Go at its best: four vectors of 8 lanes, each with
// its own running sum, and fused multiply-adds.
// Vectors come from `simd/archsimd`, which Go 1.27 has behind GOEXPERIMENT=simd.
package main

import (
	"fmt"
	"os"
	. "simd/archsimd"
	"strconv"
)

func dot(a, b []float32) float32 {
	var s0, s1, s2, s3 Float32x8
	for len(a) >= 32 && len(b) >= 32 {
		x, y := (*[32]float32)(a), (*[32]float32)(b)
		s0 = LoadFloat32x8(x[0:]).MulAdd(LoadFloat32x8(y[0:]), s0)
		s1 = LoadFloat32x8(x[8:]).MulAdd(LoadFloat32x8(y[8:]), s1)
		s2 = LoadFloat32x8(x[16:]).MulAdd(LoadFloat32x8(y[16:]), s2)
		s3 = LoadFloat32x8(x[24:]).MulAdd(LoadFloat32x8(y[24:]), s3)
		a, b = a[32:], b[32:]
	}
	var lanes [8]float32
	s0.Add(s1).Add(s2.Add(s3)).StoreArray(&lanes)
	ClearAVXUpperBits() // what follows is scalar
	var sum float32
	for _, v := range lanes {
		sum += v
	}
	for i := range a {
		sum += a[i] * b[i]
	}
	return sum
}

func main() {
	n := 1000
	if len(os.Args) > 1 {
		n, _ = strconv.Atoi(os.Args[1])
	}
	a, b := make([]float32, n), make([]float32, n)
	for i := range a {
		a[i], b[i] = float32(i%7)*0.5, float32(i%5)*0.25
	}
	total := 0.0
	for range 200 {
		total += float64(dot(a, b))
	}
	fmt.Println(strconv.FormatFloat(total, 'g', -1, 64))
}
