// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// matmul in Go: three slices, the same three loops, the inner one over the
// two rows as slices.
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
	a, b, c := make([]float64, n*n), make([]float64, n*n), make([]float64, n*n)
	for i := 0; i < n*n; i++ {
		a[i] = float64(i%7 + 1)
		b[i] = float64(i%5 - 1)
	}
	for i := 0; i < n; i++ {
		ci := c[i*n : (i+1)*n]
		for k := 0; k < n; k++ {
			x := a[i*n+k]
			bk := b[k*n : (k+1)*n]
			for j := range ci {
				ci[j] = ci[j] + x*bk[j]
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
