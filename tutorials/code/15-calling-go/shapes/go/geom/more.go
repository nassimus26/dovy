// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: CC-BY-NC-SA-4.0
// From the tutorial "Calling Go" (tutorials/15-calling-go.md), licensed like the documentation (LICENSE-DOCS).

// file: shapes/go/geom/more.go
package geom

// Scale replaces the side of each shape by what f gives for it.
func Scale(shapes []*Shape, f func(name string, side float64) float64) {
	for _, s := range shapes {
		s.Side = f(s.Name, s.Side)
	}
}

// Sides sends the number of sides of each shape, then closes the channel.
func Sides(shapes []*Shape) <-chan int {
	ch := make(chan int)
	go func() {
		for _, s := range shapes {
			ch <- s.Sides
		}
		close(ch)
	}()
	return ch
}
