// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product of two vectors of signed bytes in Go at its best: sixteen
// bytes at a time, widened, multiplied and summed in pairs.
// Vectors come from `simd/archsimd`, which Go 1.27 has behind GOEXPERIMENT=simd.
package main

import (
	"fmt"
	"os"
	. "simd/archsimd"
	"strconv"
)

func dot(a, b []int8) int64 {
	var s0, s1 Int32x8
	for len(a) >= 32 && len(b) >= 32 {
		s0 = s0.Add(LoadInt8x16(a).ExtendToInt16().DotProductPairs(LoadInt8x16(b).ExtendToInt16()))
		s1 = s1.Add(LoadInt8x16(a[16:]).ExtendToInt16().DotProductPairs(LoadInt8x16(b[16:]).ExtendToInt16()))
		a, b = a[32:], b[32:]
	}
	var lanes [8]int32
	s0.Add(s1).StoreArray(&lanes)
	ClearAVXUpperBits() // what follows is scalar
	var sum int32
	for _, v := range lanes {
		sum += v
	}
	for i := range a {
		sum += int32(a[i]) * int32(b[i])
	}
	return int64(sum)
}

func main() {
	n := 1000
	if len(os.Args) > 1 {
		n, _ = strconv.Atoi(os.Args[1])
	}
	a, b := make([]int8, n), make([]int8, n)
	for i := 0; i < n; i++ {
		a[i] = int8(i%251 - 125)
		b[i] = int8(i%241 - 120)
	}
	var total int64
	for k := 0; k < 1000; k++ {
		total += dot(a, b)
	}
	fmt.Println(total)
}
