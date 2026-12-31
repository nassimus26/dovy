// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// matmul in Go at its best: main.go's three loops, with four turns of the
// middle one done together and the inner one four lanes at a time.
// Vectors come from `simd/archsimd`, which Go 1.27 has behind GOEXPERIMENT=simd.
package main

import (
	"fmt"
	"os"
	. "simd/archsimd"
	"strconv"
)

// c += x[0] * b[0] + x[1] * b[1] + ..., over the rows of n that follow b.
func addRows(c, x, b []float64) {
	n := len(c)
	b0, b1, b2, b3 := b[:n], b[n:2*n], b[2*n:3*n], b[3*n:4*n]
	x0, x1, x2, x3 := BroadcastFloat64x4(x[0]), BroadcastFloat64x4(x[1]), BroadcastFloat64x4(x[2]), BroadcastFloat64x4(x[3])
	j := 0
	for ; j+4 <= n; j += 4 {
		v := LoadFloat64x4(c[j:])
		v = x0.MulAdd(LoadFloat64x4(b0[j:]), v)
		v = x1.MulAdd(LoadFloat64x4(b1[j:]), v)
		v = x2.MulAdd(LoadFloat64x4(b2[j:]), v)
		v = x3.MulAdd(LoadFloat64x4(b3[j:]), v)
		v.Store(c[j:])
	}
	ClearAVXUpperBits() // what follows is scalar
	for ; j < n; j++ {
		c[j] += x[0]*b0[j] + x[1]*b1[j] + x[2]*b2[j] + x[3]*b3[j]
	}
}

func main() {
	n := 20
	if len(os.Args) > 1 {
		n, _ = strconv.Atoi(os.Args[1])
	}
	a, b, c := make([]float64, n*n), make([]float64, n*n), make([]float64, n*n)
	for i := 0; i < n*n; i++ {
		a[i] = float64(i%7 + 1)
		b[i] = float64(i%5 - 1)
	}
	for i := 0; i < n; i++ {
		ci := c[i*n : (i+1)*n]
		k := 0
		for ; k+4 <= n; k += 4 {
			addRows(ci, a[i*n+k:i*n+k+4], b[k*n:(k+4)*n])
		}
		for ; k < n; k++ {
			x := a[i*n+k]
			for j, y := range b[k*n : (k+1)*n] {
				ci[j] += x * y
			}
		}
	}
	sum, trace := 0.0, 0.0
	for _, v := range c {
		sum += v
	}
	for i := 0; i < n; i++ {
		trace += c[i*n+i]
	}
	fmt.Println(int64(sum), int64(trace))
}
