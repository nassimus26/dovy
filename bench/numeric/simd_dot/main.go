// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The f32 dot product in Go, written as main.dovy is.
package main

import (
	"fmt"
	"os"
	"strconv"
)

func dot(a, b []float32) float32 {
	var sum float32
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
	for i := 0; i < n; i++ {
		a[i] = float32(i%7) * 0.5
		b[i] = float32(i%5) * 0.25
	}
	total := 0.0
	for k := 0; k < 200; k++ {
		total += float64(dot(a, b))
	}
	fmt.Println(strconv.FormatFloat(total, 'g', -1, 64))
}
