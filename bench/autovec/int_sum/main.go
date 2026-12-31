// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The sum of a list of integers in Go, sixteen at a time; Go doesn't check
// integers for overflow.
// Vectors come from `simd/archsimd`, which Go 1.27 has behind GOEXPERIMENT=simd.
package main

import (
	"fmt"
	"os"
	. "simd/archsimd"
	"strconv"
)

func total(xs []int64) int64 {
	var s0, s1, s2, s3 Int64x4
	for len(xs) >= 16 {
		x := (*[16]int64)(xs)
		s0 = s0.Add(LoadInt64x4(x[0:]))
		s1 = s1.Add(LoadInt64x4(x[4:]))
		s2 = s2.Add(LoadInt64x4(x[8:]))
		s3 = s3.Add(LoadInt64x4(x[12:]))
		xs = xs[16:]
	}
	var lanes [4]int64
	s0.Add(s1).Add(s2.Add(s3)).StoreArray(&lanes)
	ClearAVXUpperBits() // what follows is scalar
	sum := lanes[0] + lanes[1] + lanes[2] + lanes[3]
	for _, x := range xs {
		sum += x
	}
	return sum
}

func main() {
	n := 1000
	if len(os.Args) > 1 {
		n, _ = strconv.Atoi(os.Args[1])
	}
	xs := make([]int64, n)
	for i := range xs {
		xs[i] = int64(i%1000 - 500)
	}
	all := int64(0)
	for k := range 500 {
		all += total(xs) + int64(k)
	}
	fmt.Println(all)
}
