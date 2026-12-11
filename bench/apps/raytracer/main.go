// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// raytracer in Go, written as main.dovy is: a vector struct passed by
// value, spheres, one scene.

package main

import (
	"fmt"
	"math"
	"os"
	"strconv"
)

type Vec struct{ x, y, z float64 }

func (a Vec) add(b Vec) Vec     { return Vec{a.x + b.x, a.y + b.y, a.z + b.z} }
func (a Vec) sub(b Vec) Vec     { return Vec{a.x - b.x, a.y - b.y, a.z - b.z} }
func (a Vec) mul(k float64) Vec { return Vec{a.x * k, a.y * k, a.z * k} }
func (a Vec) dot(b Vec) float64 { return a.x*b.x + a.y*b.y + a.z*b.z }
func (a Vec) unit() Vec         { return a.mul(1.0 / math.Sqrt(a.dot(a))) }

type Sphere struct {
	center Vec
	radius float64
	color  Vec
	mirror float64
}

// How far along the ray the sphere is met, or -1.
func (s *Sphere) hit(origin, dir Vec) float64 {
	oc := origin.sub(s.center)
	b := oc.dot(dir)
	c := oc.dot(oc) - s.radius*s.radius
	disc := b*b - c
	if disc < 0.0 {
		return -1.0
	}
	root := math.Sqrt(disc)
	near := -b - root
	if near > 0.000001 {
		return near
	}
	far := -b + root
	if far > 0.000001 {
		return far
	}
	return -1.0
}

type Scene struct {
	spheres []*Sphere
	light   Vec
}

func (w *Scene) trace(origin, dir Vec, depth int) Vec {
	best := -1.0
	var found *Sphere
	for _, s := range w.spheres {
		t := s.hit(origin, dir)
		if t > 0.0 && (best < 0.0 || t < best) {
			best = t
			found = s
		}
	}
	if found == nil {
		return w.sky(dir)
	}
	s := found
	point := origin.add(dir.mul(best))
	normal := point.sub(s.center).unit()
	diffuse := normal.dot(w.light)
	if diffuse < 0.0 || w.shadowed(point) {
		diffuse = 0.0
	}
	own := s.color.mul(0.15 + 0.85*diffuse)
	if s.mirror == 0.0 || depth >= 4 {
		return own
	}
	bounce := dir.sub(normal.mul(2.0 * dir.dot(normal)))
	return own.mul(1.0 - s.mirror).add(w.trace(point, bounce, depth+1).mul(s.mirror))
}

func (w *Scene) shadowed(point Vec) bool {
	for _, s := range w.spheres {
		if s.hit(point, w.light) > 0.0 {
			return true
		}
	}
	return false
}

func (w *Scene) sky(dir Vec) Vec {
	t := 0.5 * (dir.y + 1.0)
	return Vec{1.0, 1.0, 1.0}.mul(1.0 - t).add(Vec{0.5, 0.7, 1.0}.mul(t))
}

func scene() *Scene {
	spheres := []*Sphere{{Vec{0.0, -1000.0, 0.0}, 1000.0, Vec{0.8, 0.8, 0.8}, 0.25}}
	var x int64 = 1
	for i := 0; i < 10; i++ {
		x = x * 48271 % 2147483647
		red := float64(x%100) / 100.0
		green := float64(x/100%100) / 100.0
		blue := float64(x/10000%100) / 100.0
		radius := 0.3 + float64(x/1000000%30)/100.0
		center := Vec{float64(i%5)*1.5 - 3.0, radius, float64(i/5)*2.0 + 1.0}
		mirror := 0.0
		if i%3 == 0 {
			mirror = 0.6
		}
		spheres = append(spheres, &Sphere{center, radius, Vec{red, green, blue}, mirror})
	}
	return &Scene{spheres, Vec{-0.5, 1.0, -0.6}.unit()}
}

func clamp(v float64) float64 {
	if v < 0.0 {
		return 0.0
	}
	if v > 1.0 {
		return 1.0
	}
	return v
}

func main() {
	n := 100
	if len(os.Args) > 1 {
		n, _ = strconv.Atoi(os.Args[1])
	}
	world := scene()
	eye := Vec{0.0, 1.5, -5.0}
	size := float64(n)
	red, green, blue := 0.0, 0.0, 0.0
	for py := 0; py < n; py++ {
		for px := 0; px < n; px++ {
			color := Vec{0.0, 0.0, 0.0}
			for sub := 0; sub < 4; sub++ {
				dx := (float64(px)+0.25+0.5*float64(sub%2))/size - 0.5
				dy := 0.5 - (float64(py)+0.25+0.5*float64(sub/2))/size
				color = color.add(world.trace(eye, Vec{dx, dy - 0.1, 1.0}.unit(), 0))
			}
			red += clamp(color.x * 0.25)
			green += clamp(color.y * 0.25)
			blue += clamp(color.z * 0.25)
		}
	}
	fmt.Println(red, green, blue)
}
