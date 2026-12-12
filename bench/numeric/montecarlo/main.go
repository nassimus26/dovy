// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// montecarlo in Go, the loop of main.dovy.
package main

import (
	"fmt"
	"math"
	"os"
	"strconv"
)

func main() {
	size := 1000
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	x, inside, under := 1, 0, 0
	distance := 0.0
	for i := 0; i < size; i++ {
		x = x * 48271 % 2147483647
		u := float64(x) / 2147483647.0
		x = x * 48271 % 2147483647
		v := float64(x) / 2147483647.0
		d2 := float64(u*u) + float64(v*v)
		if d2 < 1.0 {
			inside++
			distance += math.Sqrt(d2)
		}
		if v < u*u {
			under++
		}
	}
	pi := 4.0 * float64(inside) / float64(size)
	fmt.Println(inside, pi, distance, under)
}
