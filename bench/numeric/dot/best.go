// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product in Go at its best: four vectors of 4 lanes, each with
// its own running sum, and fused multiply-adds.
// Vectors come from `simd/archsimd`, which Go 1.27 has behind GOEXPERIMENT=simd.
package main

import (
	"fmt"
	"os"
	. "simd/archsimd"
	"strconv"
)

func dot(a, b []float64) float64 {
	var s0, s1, s2, s3 Float64x4
	for len(a) >= 16 && len(b) >= 16 {
		x, y := (*[16]float64)(a), (*[16]float64)(b)
		s0 = LoadFloat64x4(x[0:]).MulAdd(LoadFloat64x4(y[0:]), s0)
		s1 = LoadFloat64x4(x[4:]).MulAdd(LoadFloat64x4(y[4:]), s1)
		s2 = LoadFloat64x4(x[8:]).MulAdd(LoadFloat64x4(y[8:]), s2)
		s3 = LoadFloat64x4(x[12:]).MulAdd(LoadFloat64x4(y[12:]), s3)
		a, b = a[16:], b[16:]
	}
	var lanes [4]float64
	s0.Add(s1).Add(s2.Add(s3)).StoreArray(&lanes)
	ClearAVXUpperBits() // what follows is scalar
	var sum float64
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
	a, b := make([]float64, n), make([]float64, n)
	for i := range a {
		a[i], b[i] = float64(i%7)*0.5, float64(i%5)*0.25
	}
	total := 0.0
	for range 200 {
		total += float64(dot(a, b))
	}
	fmt.Println(strconv.FormatFloat(total, 'g', -1, 64))
}
