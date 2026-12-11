// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The dot product of two vectors of signed bytes in Go, summed in 32 bits
// as main.dovy's lanes are.
package main

import (
	"fmt"
	"os"
	"strconv"
)

func dot(a, b []int8) int64 {
	var sum int32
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
