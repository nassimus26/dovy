// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: CC-BY-NC-ND-4.0
// From the tutorial "Calling Go" (tutorials/15-calling-go.md), licensed like the documentation (LICENSE-DOCS).

// file: shapes/go/geom/geom.go
// Package geom measures shapes.
package geom

import (
	"errors"
	"fmt"
	"math"
)

// Shape is a regular polygon.
type Shape struct {
	Name  string
	Sides int
	Side  float64
}

// NewShape makes a regular polygon.
func NewShape(name string, sides int, side float64) *Shape {
	return &Shape{Name: name, Sides: sides, Side: side}
}

// Perimeter is the length around the shape.
func (s *Shape) Perimeter() float64 { return float64(s.Sides) * s.Side }

// Area is the area of the regular polygon, to three decimals.
func (s *Shape) Area() float64 {
	n := float64(s.Sides)
	area := n * s.Side * s.Side / (4 * math.Tan(math.Pi/n))
	return math.Round(area*1000) / 1000
}

func (s *Shape) String() string { return fmt.Sprintf("%s(%d×%g)", s.Name, s.Sides, s.Side) }

// ErrTooFew is returned for a polygon with fewer than three sides.
var ErrTooFew = errors.New("a polygon needs three sides")

// Parse reads "name sides side", like "square 4 2".
func Parse(text string) (*Shape, error) {
	var s Shape
	if _, err := fmt.Sscanf(text, "%s %d %g", &s.Name, &s.Sides, &s.Side); err != nil {
		return nil, err
	}
	if s.Sides < 3 {
		return nil, ErrTooFew
	}
	return &s, nil
}

// Total adds the areas of the shapes.
func Total(shapes []*Shape) float64 {
	t := 0.0
	for _, s := range shapes {
		t += s.Area()
	}
	return t
}

// Root is the square root of x, and panics on a negative x.
func Root(x float64) float64 {
	if x < 0 {
		panic(fmt.Sprintf("Root(%g): negative", x))
	}
	return math.Sqrt(x)
}
