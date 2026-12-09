// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// dispatch in Go, written as main.dovy is: an interface.
package main

import (
	"fmt"
	"os"
	"strconv"
)

type Shape interface{ Area() float64 }

type Circle struct{ r float64 }
type Square struct{ side float64 }
type Rect struct{ w, h float64 }

func (c *Circle) Area() float64 { return 3.141592653589793 * c.r * c.r }
func (s *Square) Area() float64 { return s.side * s.side }
func (r *Rect) Area() float64   { return r.w * r.h }

func total(shapes []Shape) float64 {
	sum := 0.0
	for _, s := range shapes {
		sum += s.Area()
	}
	return sum
}

func main() {
	size := 1000
	if len(os.Args) > 1 {
		size, _ = strconv.Atoi(os.Args[1])
	}
	x := 1
	shapes := []Shape{}
	for i := 0; i < size; i++ {
		x = x * 48271 % 2147483647
		d := float64(x%100) / 10.0
		switch x % 3 {
		case 0:
			shapes = append(shapes, &Circle{d})
		case 1:
			shapes = append(shapes, &Square{d})
		default:
			shapes = append(shapes, &Rect{d, d / 2.0})
		}
	}
	sum := 0.0
	for k := 0; k < 10; k++ {
		sum += total(shapes)
	}
	fmt.Println(strconv.FormatFloat(sum, 'g', -1, 64))
}
