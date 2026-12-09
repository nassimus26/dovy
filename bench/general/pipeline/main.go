// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// pipeline in Go, written as main.dovy is. Go has no map and filter on
// slices: these generic helpers are how Go code writes them.
package main

import (
	"fmt"
	"os"
	"strconv"
)

func Map[T, R any](xs []T, f func(T) R) []R {
	out := make([]R, 0, len(xs))
	for _, x := range xs {
		out = append(out, f(x))
	}
	return out
}

func Filter[T any](xs []T, f func(T) bool) []T {
	out := []T{}
	for _, x := range xs {
		if f(x) {
			out = append(out, x)
		}
	}
	return out
}

func Fold[T, A any](xs []T, init A, f func(A, T) A) A {
	acc := init
	for _, x := range xs {
		acc = f(acc, x)
	}
	return acc
}

func main() {
	size := 1000
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	x := 1
	xs := make([]int, 0, size)
	for i := 0; i < size; i++ {
		x = x * 48271 % 2147483647
		xs = append(xs, x%100000)
	}
	result := 0
	for round := 1; round <= 10; round++ {
		a := Map(xs, func(v int) int { return v*round + 1 })
		b := Filter(a, func(v int) bool { return v%2 == 0 })
		c := Map(b, func(v int) int { return v / 2 })
		r := Fold(c, 0, func(acc, v int) int { return (acc + v) % 1000000007 })
		result = (result + r) % 1000000007
	}
	fmt.Println(result)
}
