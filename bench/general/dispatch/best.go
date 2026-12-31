// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch in Go at its best: Go has no sum types, so a shape is its kind
// beside its numbers, the shapes themselves in one slice, and a switch.
package main

import (
	"fmt"
	"os"
	"strconv"
)

type kind int

const (
	circle kind = iota
	square
	rect
)

type shape struct {
	kind kind
	a, b float64
}

func (s *shape) area() float64 {
	switch s.kind {
	case circle:
		return 3.141592653589793 * s.a * s.a
	case square:
		return s.a * s.a
	default:
		return s.a * s.b
	}
}

func total(shapes []shape) float64 {
	sum := 0.0
	for i := range shapes {
		sum += shapes[i].area()
	}
	return sum
}

func main() {
	size := 1000
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	x := 1
	shapes := make([]shape, size)
	for i := range shapes {
		x = x * 48271 % 2147483647
		d := float64(x%100) / 10.0
		shapes[i] = shape{kind(x % 3), d, d / 2.0}
	}
	sum := 0.0
	for range 10 {
		sum += total(shapes)
	}
	fmt.Println(strconv.FormatFloat(sum, 'g', -1, 64))
}
